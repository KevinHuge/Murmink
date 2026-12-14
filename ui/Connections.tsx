import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  AudioLines,
  Check,
  LockKeyhole,
  LoaderCircle,
  Pencil,
  Plus,
  Trash2,
  X,
  Waypoints,
  Asterisk,
} from "lucide-react";
import type { Config, Connection } from "./main";

type Protocol = Connection["protocol"];
type Translate = (zh: string, en: string) => string;
type Props = {
  c: Config;
  saved: Config;
  t: Translate;
  busy: boolean;
  edit: (changes: Partial<Config>) => void;
  commit: (next: Config, id: string, key?: string) => Promise<void>;
};
const protocols = {
  openai: {
    icon: Waypoints,
    name: "OpenAI",
    path: "/chat/completions",
    url: "https://api.openai.com/v1",
  },
  anthropic: {
    icon: Asterisk,
    name: "Anthropic",
    path: "/messages",
    url: "https://api.anthropic.com/v1",
  },
  transcription: {
    icon: AudioLines,
    name: "Audio Transcriptions",
    path: "/audio/transcriptions",
    url: "https://api.openai.com/v1",
  },
};
const types = Object.keys(protocols) as Protocol[];
function selected(c: Config, x: Connection) {
  return x.protocol === "transcription"
    ? c.engine === "remote" && c.speechId === x.id
    : c.writeId === x.id;
}
export function Connections(props: Props) {
  const { c, t, saved, edit } = props;
  const [draft, open] = useState<Connection>();
  const add = (protocol: Protocol) =>
    open({
      id: crypto.randomUUID(),
      protocol,
      baseUrl: protocols[protocol].url,
      name: "",
      model: "",
    });
  const descriptions = {
    openai: t(
      "文字改写 · 兼容第三方平台和本地服务",
      "Writing · Hosted and local providers",
    ),
    anthropic: t("文字改写 · Claude 系列模型", "Writing · Claude models"),
    transcription: t(
      "语音识别 · 兼容 OpenAI 的转写服务",
      "Speech · OpenAI-compatible transcription",
    ),
  };
  function action(active: boolean, pending: boolean, choose: () => void) {
    return active ? (
      <span className="chosen">
        <Check size={14} />
        {pending ? t("切换中", "Switching") : t("使用中", "Active")}
      </span>
    ) : (
      <button disabled={props.busy} onClick={choose}>
        {t("使用", "Use")}
      </button>
    );
  }
  return (
    <>
      {c.connections.length > 0 && (
        <section className="connectionGroup">
          <h2>{t("已配置", "Your connections")}</h2>
          <div className="modelList box">
            {c.connections.map((x) => {
              const speech = x.protocol === "transcription";
              const { icon: Icon, name } = protocols[x.protocol];
              return (
                <div className="modelRow" key={x.id}>
                  <i className="badge">
                    <Icon size={18} />
                  </i>
                  <div className="meta">
                    <b>{x.name || x.model}</b>
                    <p>
                      {[
                        speech
                          ? t("语音识别", "Speech")
                          : t("文字改写", "Writing"),
                        name,
                        x.name === x.model ? "" : x.model,
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </p>
                  </div>
                  {action(selected(c, x), !selected(saved, x), () =>
                    edit(
                      speech
                        ? { engine: "remote", speechId: x.id }
                        : { writeId: x.id },
                    ),
                  )}
                  <button
                    className="flat iconButton"
                    aria-label={t("编辑 ", "Edit ") + (x.name || x.model)}
                    onClick={() => open(x)}
                  >
                    <Pencil size={15} />
                  </button>
                </div>
              );
            })}
          </div>
        </section>
      )}
      <section className="connectionGroup">
        <h2>{t("添加连接", "Add connection")}</h2>
        <div className="modelList box">
          {types.map((type) => {
            const { icon: Icon, name } = protocols[type];
            return (
              <button
                key={type}
                className={"provider " + type}
                onClick={() => add(type)}
              >
                <i className="badge">
                  <Icon size={19} />
                </i>
                <span className="meta">
                  <b>
                    {type === "openai"
                      ? t("OpenAI 兼容", "OpenAI compatible")
                      : name}
                  </b>
                  <small>{descriptions[type]}</small>
                </span>
                <Plus size={16} />
              </button>
            );
          })}
        </div>
        <p className="privacyNote">
          <LockKeyhole size={14} />
          {t(
            "密钥保存在系统钥匙串。启用语音服务会发送录音，启用改写服务只发送文字。",
            "Keys stay in the system keychain. Speech services receive audio. Writing services receive text only.",
          )}
        </p>
      </section>
      {draft && (
        <Editor {...props} initial={draft} close={() => open(undefined)} />
      )}
    </>
  );
}
function Editor({
  initial,
  close,
  c,
  commit,
  t,
  busy,
}: Props & { initial: Connection; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [data, set] = useState(initial),
    [secret, password] = useState(""),
    [waiting, wait] = useState(""),
    [error, fail] = useState(""),
    [tested, pass] = useState(false),
    [confirm, ask] = useState(false);
  const editing = c.connections.some((x) => x.id === initial.id);
  const spec = protocols[data.protocol],
    speech = data.protocol === "transcription";
  const connection = {
    ...data,
    model: data.model.trim(),
    baseUrl: data.baseUrl.trim().replace(/\/+$/, ""),
    name: data.name.trim() || data.model.trim(),
  };
  const sameAddress =
    initial.protocol === connection.protocol &&
    initial.baseUrl.trim().replace(/\/+$/, "") === connection.baseUrl;
  const valid = !!connection.baseUrl && !!connection.model;
  const duplicatePath = connection.baseUrl.endsWith(spec.path);
  useEffect(() => {
    const node = dialog.current!;
    node.showModal();
    node.querySelector<HTMLInputElement>('input[name="model"]')?.focus();
    return () => node.close();
  }, []);
  const patch = (p: Partial<Connection>) => {
    if (p.baseUrl !== undefined || p.protocol !== undefined) password("");
    set({ ...data, ...p });
    pass(false);
    fail("");
    ask(false);
  };
  const execute = async (op: "test" | "save" | "remove") => {
    if (waiting) return;
    if (op !== "remove" && duplicatePath) {
      fail(
        t(
          "请去掉地址末尾的 " + spec.path + "，应用会自动添加。",
          "Remove " +
            spec.path +
            " from the base URL. The app appends it automatically.",
        ),
      );
      return;
    }
    wait(op);
    fail("");
    pass(false);
    try {
      const key = secret.trim() || (editing && sameAddress ? null : "");
      if (op === "test") {
        await invoke("test_connection", {
          connection,
          key,
        });
        pass(true);
        return;
      }
      const next = { ...c };
      if (op === "remove") {
        next.connections = c.connections.filter((x) => x.id !== initial.id);
        if (c.writeId === initial.id) next.writeId = "";
        if (c.speechId === initial.id) {
          next.speechId = "";
          if (c.engine === "remote")
            throw new Error(
              t(
                "请先在模型库切换语音模型，再删除此连接。",
                "Switch speech models in the library before removing this connection.",
              ),
            );
        }
      } else {
        next.connections = editing
          ? c.connections.map((x) => (x.id === data.id ? connection : x))
          : [...c.connections, connection];
      }
      await commit(
        next,
        data.id,
        op === "remove" ? undefined : key || undefined,
      );
      close();
    } catch (e) {
      fail(String(e));
    } finally {
      wait("");
    }
  };
  return (
    <dialog
      className="editor"
      ref={dialog}
      aria-labelledby="connectionTitle"
      onCancel={(e) => {
        e.preventDefault();
        if (!waiting || waiting === "test") close();
      }}
    >
      <form
        autoComplete="off"
        onKeyDown={(e) => {
          if (
            (e.metaKey || e.ctrlKey) &&
            e.key.toLowerCase() === "s" &&
            !e.nativeEvent.isComposing
          ) {
            e.preventDefault();
            e.currentTarget.requestSubmit();
          }
        }}
        onSubmit={(e) => {
          e.preventDefault();
          if (valid && !busy && !confirm) void execute("save");
        }}
      >
        <div className="sectionTitle">
          <h2 id="connectionTitle">
            {editing
              ? t("编辑连接", "Edit connection")
              : speech
                ? t("添加语音识别", "Add transcription")
                : t("添加文字改写", "Add writing model")}
          </h2>
          <button
            type="button"
            className="flat"
            aria-label={t("关闭", "Close")}
            onClick={close}
            disabled={!!waiting && waiting !== "test"}
          >
            <X size={17} />
          </button>
        </div>
        <fieldset disabled={!!waiting || confirm}>
          {speech ? (
            <b className="audioTitle">
              <AudioLines size={17} />
              Audio Transcriptions
            </b>
          ) : (
            <div className="tabs">
              {(["openai", "anthropic"] as const).map((protocol) => {
                const item = protocols[protocol];
                return (
                  <button
                    type="button"
                    key={protocol}
                    aria-pressed={protocol === data.protocol}
                    className={protocol === data.protocol ? "current" : ""}
                    onClick={() => {
                      if (protocol !== data.protocol)
                        patch({
                          protocol,
                          baseUrl:
                            data.baseUrl === spec.url ? item.url : data.baseUrl,
                        });
                    }}
                  >
                    {item.name}
                    {protocol === "openai" ? t(" 兼容", " compatible") : ""}
                  </button>
                );
              })}
            </div>
          )}
          <label>
            {t("服务地址", "Base URL")}
            <input
              spellCheck={false}
              type="url"
              required
              value={data.baseUrl}
              placeholder={spec.url}
              onChange={(e) => patch({ baseUrl: e.target.value })}
            />
          </label>
          <small className="route">
            {t("自动补全", "Appends")} <code>{spec.path}</code>
          </small>
          <label>
            {t("模型 ID", "Model ID")}
            <input
              spellCheck={false}
              required
              name="model"
              value={data.model}
              placeholder={t(
                "填写服务商提供的模型 ID",
                "Enter the provider’s model ID",
              )}
              onChange={(e) => patch({ model: e.target.value })}
            />
          </label>
          <label>
            API Key
            <input
              autoComplete="new-password"
              type="password"
              value={secret}
              onChange={(e) => {
                password(e.target.value);
                fail("");
                pass(false);
              }}
              placeholder={
                editing && sameAddress
                  ? t("留空保留原密钥", "Leave blank to keep the current key")
                  : t("无需密钥时可留空", "Optional for servers without a key")
              }
            />
          </label>
          {editing && !sameAddress && (
            <small className="route">
              {t(
                "地址或协议已更改，请重新输入密钥。",
                "Address or protocol changed. Re-enter the key.",
              )}
            </small>
          )}
          <label>
            {t("显示名称", "Display name")}
            <input
              value={data.name}
              placeholder={
                connection.model ||
                t("可选，默认使用模型 ID", "Optional, defaults to model ID")
              }
              onChange={(e) => patch({ name: e.target.value })}
            />
          </label>
        </fieldset>
        <div className="testLine">
          <button
            type="button"
            onClick={() => execute("test")}
            disabled={!valid || !!waiting || confirm}
          >
            {waiting === "test" && <LoaderCircle size={14} className="spin" />}
            {t("测试连接", "Test connection")}
          </button>
          {tested ? (
            <span className="chosen" role="status">
              <Check size={15} />
              {t("连接成功", "Connected")}
            </span>
          ) : (
            <small>
              {t(
                "发送内置样例，服务商可能计费。",
                "Sends a sample. Charges may apply.",
              )}
            </small>
          )}
        </div>
        {error && (
          <p role="alert" className="warning">
            {error}
          </p>
        )}
        {confirm ? (
          <div className="tools">
            <p className="grow">
              {t("删除连接及其密钥？", "Remove this connection and its key?")}
            </p>
            <button
              type="button"
              disabled={!!waiting}
              onClick={() => ask(false)}
            >
              {t("取消", "Cancel")}
            </button>
            <button
              type="button"
              className="danger"
              disabled={!!waiting || busy}
              onClick={() => execute("remove")}
            >
              {t("确认删除", "Delete")}
            </button>
          </div>
        ) : (
          <div className="tools">
            {editing && (
              <button
                type="button"
                className="flat danger"
                aria-label={t("删除连接", "Delete connection")}
                disabled={!!waiting}
                onClick={() => ask(true)}
              >
                <Trash2 size={16} />
              </button>
            )}
            <small className="grow">
              {!editing
                ? t("添加后可在列表中启用", "Enable from the list after adding")
                : ""}
            </small>
            <button
              type="button"
              disabled={!!waiting && waiting !== "test"}
              onClick={close}
            >
              {t("取消", "Cancel")}
            </button>
            <button
              type="submit"
              className="primary"
              disabled={!valid || !!waiting || busy}
            >
              {editing ? t("完成", "Done") : t("添加连接", "Add connection")}
            </button>
          </div>
        )}
      </form>
    </dialog>
  );
}
