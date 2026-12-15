import {
  ModelSource,
  modelTitle,
  size as formatSize,
  type Installed,
  type Install,
} from "./ModelSource";
import { OnlineModels, languages } from "./OnlineModels";
import { useState, useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ArrowUpRight,
  Check,
  Download,
  FolderOpen,
  Mic2,
  Monitor,
  Pause,
  Globe,
  Link2,
  Trash2,
  RefreshCw,
  Search,
  Sparkles,
  WandSparkles,
  Waves,
} from "lucide-react";
import { isLocalWriter, chooseLocal } from "./modelChoices";
import type { Config, Status } from "./main";

type PanelProps = {
  c: Config;
  st: Status;
  t: (zh: string, en: string) => string;
  edit: (patch: Partial<Config>) => void;
  go: (page: string) => void;
  run: (fn: () => Promise<unknown>) => Promise<void>;
  writingLibrary: boolean;
  say: (text: string) => void;
  installing: string;
  progress?: number;
  install: Install;
  downloads: Installed[];
  selectSpeech: (patch: Partial<Config>) => void;
  pause: () => void;
  removeModel: (item: Installed) => Promise<void>;
  locked: boolean;
};
const recommendations = [
  ["qwen3:1.7b", "Qwen 3 · 1.7B", "1.4 GB"],
  ["qwen3:4b", "Qwen 3 · 4B", "2.6 GB"],
  ["qwen2.5:7b", "Qwen 2.5 · 7B", "4.7 GB"],
];
export function Library({
  c,
  st,
  t,
  go,
  run,
  edit,
  installing,
  selectSpeech,
  downloads,
  progress = 0,
  writingLibrary,
  install,
  pause,
  removeModel,
  locked,
  say,
}: PanelProps) {
  const [onlyDownloaded, onlyLocal] = useState(false);
  const filtered = onlyDownloaded && downloads.length > 0;
  const [catalog, openCatalog] = useState<string>();
  const [removing, confirmRemove] = useState<Installed>();
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (removing) dialog.current?.showModal();
  }, [removing]);
  const [adding, showSource] = useState(false);
  const [writing, mode] = useState(writingLibrary),
    [query, filter] = useState(""),
    [local, models] = useState<string[]>(),
    [online, setOnline] = useState<boolean>(),
    [checking, check] = useState(false);
  const find = async () => {
    check(true);
    try {
      const names = await invoke<string[]>("list_ollama");
      models(names);
      setOnline(true);
    } catch {
      setOnline(false);
      models([]);
    } finally {
      check(false);
    }
  };
  useEffect(() => {
    if (writingLibrary) void find();
  }, [writingLibrary]);
  const options = [
    [
      "qwenLarge",
      "Qwen3-ASR 1.7B",
      t(
        "默认推荐 · 中英混说高精度 · 支持个人词典热词",
        "Recommended · Mixed Chinese & English · Dictionary hotwords",
      ),
      st.appleSilicon ? "1.61 GB" : "2.40 GB",
    ],
    [
      "qwen",
      "Qwen3-ASR 0.6B",
      t("轻量更快 · 自动识别语言", "Lightweight & faster · Automatic language"),
      st.appleSilicon ? "1.01 GB" : "879 MB",
    ],
    ...(st.os === "macos"
      ? [
          [
            "apple",
            "Apple Speech",
            t(
              "系统内置备选 · 需已安装语音资源",
              "Built-in fallback · Requires speech assets",
            ),
            "macOS 26+",
          ],
        ]
      : []),
  ];
  const available: Record<string, boolean> = {
    apple: true,
    qwen: st.qwen,
    qwenLarge: st.qwenLarge,
  };
  const match = (...words: string[]) =>
    words.join(" ").toLowerCase().includes(query.toLowerCase().trim());
  const downloading = () => (
    <button className="progressBtn" disabled={progress >= 100} onClick={pause}>
      <span style={{ width: progress + "%" }} />
      {progress >= 100 ? (
        t("校验中", "Verifying")
      ) : (
        <>
          <Pause size={13} />
          {progress}%
        </>
      )}
    </button>
  );
  const use = (selected: boolean, choose: () => void, pending: boolean) =>
    selected ? (
      <span className="chosen">
        <Check size={14} />
        {pending ? t("切换中", "Switching") : t("使用中", "Active")}
      </span>
    ) : (
      <button
        disabled={locked}
        title={
          locked
            ? t("当前任务结束后可切换", "Switch after the current task")
            : undefined
        }
        onClick={choose}
      >
        {t("使用", "Use")}
      </button>
    );
  const get = (key: string) =>
    installing === key ? (
      downloading()
    ) : (
      <button
        disabled={!!installing || (key.startsWith("ollama/") && !online)}
        onClick={async () => {
          await install(
            key,
            options.find(([id]) => id === key)?.[1] ||
              key.replace(/^ollama\//, ""),
          );
          if (key.startsWith("ollama/")) await find();
        }}
      >
        <Download size={14} />
        {t("下载", "Install")}
      </button>
    );
  const browse = () =>
    run(async () => {
      const path = await invoke<string | null>("pick_model");
      if (path) selectSpeech({ engine: "custom", customPath: path });
    });
  const sources = c.connections.filter((x) =>
    writing ? x.protocol !== "transcription" : x.protocol === "transcription",
  );
  const card = (
    id: string,
    name: string,
    desc: string,
    size: string,
    action: React.ReactNode,
    active = false,
  ) => {
    if (!match(name, desc, size)) return null;
    const Icon =
      id === "apple"
        ? Monitor
        : id.startsWith("qwen") && !writing
          ? Sparkles
          : id === "custom"
            ? FolderOpen
            : writing
              ? WandSparkles
              : Waves;
    return (
      <section key={id} className={"modelRow " + (active ? "selected" : "")}>
        <i
          className={
            "badge " +
            (id === "apple"
              ? "apple"
              : id.startsWith("qwen") && !writing
                ? "qwen"
                : writing
                  ? "llm"
                  : "")
          }
        >
          <Icon size={20} />
        </i>
        <div className="meta">
          <b>{name}</b>
          <p>{desc}</p>
        </div>
        <small>{size}</small>
        {action}
      </section>
    );
  };
  const managed = (item: Installed | undefined, action: React.ReactNode) => {
    if (!item) return action;
    const selected = (v: Config) =>
      v.engine === item.model.id ||
      (v.engine === "custom" && v.customPath === item.path);
    const active = selected(c) || selected(st.config);
    const hint = active
      ? t("请先切换到其他模型", "Switch to another model first")
      : t("删除模型", "Delete model");
    return (
      <div className="tools modelActions">
        {action}
        <button
          className="flat iconButton removeModel"
          title={hint}
          aria-label={hint + " · " + modelTitle(item.model)}
          disabled={active || !!installing || locked}
          onClick={() => confirmRemove(item)}
        >
          <Trash2 size={15} />
        </button>
      </div>
    );
  };
  if (catalog !== undefined)
    return (
      <OnlineModels
        t={t}
        initial={catalog}
        installed={downloads}
        installing={installing}
        back={() => {
          openCatalog(undefined);
          filter("");
        }}
        action={({ model, source }) => {
          const item = downloads.find(
            (d) => d.model.id === (model.preset || model.id),
          );
          if (item || (model.preset && available[model.preset])) {
            const engine = model.preset || "custom";
            const matches = (v: Config) =>
              v.engine === engine &&
              (engine !== "custom" || v.customPath === item?.path);
            return use(
              matches(c),
              () =>
                selectSpeech(
                  engine === "custom"
                    ? { engine, customPath: item!.path }
                    : { engine },
                ),
              !matches(st.config),
            );
          }
          const key = "hub/" + model.id;
          return key === installing ? (
            downloading()
          ) : (
            <button
              disabled={!!installing}
              onClick={() =>
                void install(key, modelTitle(model), source, model.preset)
              }
            >
              <Download size={14} />
              {t("下载", "Install")}
            </button>
          );
        }}
      />
    );
  const extras = (local ?? [])
    .filter((name) => !recommendations.some(([key]) => key === name))
    .map((name) => [name, name, ""]);
  return (
    <>
      <div className="row">
        <div className="tabs">
          {[false, true].map((isWrite) => (
            <button
              key={String(isWrite)}
              aria-pressed={isWrite === writing}
              className={isWrite === writing ? "current" : ""}
              onClick={() => {
                mode(isWrite);
                filter("");
                if (isWrite && online == null) void find();
              }}
            >
              {isWrite ? <WandSparkles size={15} /> : <Mic2 size={15} />}
              {isWrite ? t("文字改写", "Writing") : t("语音识别", "Speech")}
            </button>
          ))}
        </div>
        <div className="tools librarySearch">
          <div className="search">
            <Search size={16} />
            <input
              type="search"
              value={query}
              placeholder={
                writing
                  ? t("搜索模型", "Search models")
                  : t("筛选本地模型", "Filter local")
              }
              onKeyDown={(e) => {
                if (
                  !writing &&
                  !e.nativeEvent.isComposing &&
                  e.key === "Enter" &&
                  query.includes("/") &&
                  !installing
                )
                  showSource(true);
              }}
              onChange={(e) => filter(e.target.value)}
            />
          </div>
          {!writing && (
            <button
              className="primary"
              disabled={query.includes("/") && !!installing}
              onClick={() =>
                query.includes("/")
                  ? showSource(true)
                  : openCatalog(query.trim())
              }
            >
              {query.includes("/") ? (
                <>
                  <Link2 size={15} />
                  {t("从链接添加", "Add from link")}
                </>
              ) : (
                <>
                  <Globe size={15} />
                  {t("在线搜索", "Search online")}
                </>
              )}
            </button>
          )}
        </div>
      </div>
      {!writing ? (
        <>
          <div className="sectionTitle">
            <div className="tools">
              <h2>{t("本地模型", "Local models")}</h2>
              {downloads.length > 0 && (
                <button
                  className="downloadFilter"
                  aria-pressed={filtered}
                  onClick={() => onlyLocal(!filtered)}
                  title={t("只看已下载的模型", "Show downloaded models only")}
                >
                  {t("已下载", "Installed")} {downloads.length} ·{" "}
                  {formatSize(downloads.reduce((n, d) => n + d.bytes, 0))}
                </button>
              )}
            </div>
            <div className="tools">
              <button className="link" onClick={browse}>
                <FolderOpen size={15} />
                {t("导入目录", "Import folder")}
              </button>
              <button
                className="link"
                disabled={!!installing}
                onClick={() => showSource(true)}
              >
                <Link2 size={15} />
                {t("从链接添加", "Add from link")}
              </button>
            </div>
          </div>
          <div className="box modelList speechList">
            {options.map(([key, name, desc, size]) => {
              const item = downloads.find((d) => d.model.preset === key);
              if (filtered && !item) return null;
              const action = available[key]
                ? use(
                    c.engine === key,
                    () => selectSpeech({ engine: key }),
                    key !== st.config.engine,
                  )
                : get(key);
              return card(
                key,
                name,
                desc,
                item ? formatSize(item.bytes) : size,
                item ? (
                  managed(item, action)
                ) : (
                  <div className="tools modelActions noDelete">{action}</div>
                ),
                key === c.engine,
              );
            })}
            {downloads
              .filter((d) => !d.model.preset)
              .map((item) => {
                const { model, path } = item;
                const active = c.engine === "custom" && c.customPath === path;
                const lang = languages(model, t);
                return card(
                  model.id,
                  modelTitle(model),
                  [
                    model.provider,
                    model.repo?.split("/")[0] ||
                      (model.format === "Archive" ? "ONNX" : model.format),
                    lang,
                  ]
                    .filter(Boolean)
                    .join(" · "),
                  formatSize(item.bytes),
                  managed(
                    item,
                    use(
                      active,
                      () =>
                        selectSpeech({ engine: "custom", customPath: path }),
                      st.config.engine !== "custom" ||
                        st.config.customPath !== path,
                    ),
                  ),
                  active,
                );
              })}
            {!filtered &&
              c.customPath &&
              !downloads.some((x) => x.path === c.customPath) &&
              card(
                "custom",
                c.customPath.split(/[\\/]/).at(-1) ?? "ONNX",
                c.customPath,
                "ONNX",
                use(
                  c.engine === "custom",
                  () => selectSpeech({ engine: "custom" }),
                  c.engine !== st.config.engine,
                ),
                c.engine === "custom",
              )}
            <p className="nothing">
              {t("没有匹配的本地模型", "No matching local models")}
              {query.trim() && !query.includes("/") && (
                <button
                  className="link"
                  onClick={() => openCatalog(query.trim())}
                >
                  {t("在线搜索", "Search online")}
                </button>
              )}
              {query.includes("/") && (
                <button
                  disabled={!!installing}
                  onClick={() => showSource(true)}
                >
                  {t("从链接添加", "Add from link")}
                </button>
              )}
            </p>
          </div>
          {removing && (
            <dialog
              ref={dialog}
              className="editor removeDialog"
              aria-labelledby="deleteTitle"
              onCancel={() => confirmRemove(undefined)}
            >
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  confirmRemove(undefined);
                  void removeModel(removing);
                }}
              >
                <h2 id="deleteTitle">
                  {t("删除本地模型？", "Delete local model?")}
                </h2>
                <b>{modelTitle(removing.model)}</b>
                {removing.model.repo && <small>{removing.model.repo}</small>}
                <p>
                  {removing.model.provider} · {formatSize(removing.bytes)}
                </p>
                <p>
                  {t(
                    "将永久删除本机上的这份模型文件。再次使用需重新下载。",
                    "This permanently deletes this local copy. Download it again to use it.",
                  )}
                </p>
                <div className="tools">
                  <button
                    type="button"
                    autoFocus
                    onClick={() => confirmRemove(undefined)}
                  >
                    {t("取消", "Cancel")}
                  </button>
                  <button
                    type="submit"
                    className="danger"
                    disabled={!!installing || locked}
                  >
                    <Trash2 size={14} />
                    {t("确认删除", "Delete model")}
                  </button>
                </div>
              </form>
            </dialog>
          )}
          {adding && (
            <ModelSource
              t={t}
              installed={downloads}
              available={available}
              useExisting={(engine, path) => {
                filter("");
                selectSpeech(path ? { engine, customPath: path } : { engine });
              }}
              initial={query.includes("/") ? query.trim() : ""}
              close={() => showSource(false)}
              install={(kind, name, source, preset) => {
                filter("");
                return install(kind, name, source, preset);
              }}
            />
          )}
          <details className="credits">
            <summary>
              {t("模型来源与校验", "Model sources and checksums")}
            </summary>
            <small>
              {t(
                "0.6B 由 sherpa-onnx 提供，1.7B 为 Hugging Face 社区转换版。两者均在安装前校验 SHA-256，原始权重为 Apache-2.0。",
                "0.6B via sherpa-onnx, 1.7B via Hugging Face community conversion. SHA-256 verified. Original weights Apache-2.0.",
              )}
            </small>
          </details>
          {c.engine.startsWith("qwen") && st.os === "macos" && (
            <label className="box inlineSetting">
              {t(
                "预热时临时使用已就绪的 Apple Speech",
                "Use available Apple Speech during warmup",
              )}
              <input
                type="checkbox"
                checked={c.fallbackApple}
                onChange={(e) => edit({ fallbackApple: e.target.checked })}
              />
            </label>
          )}
        </>
      ) : (
        <>
          <div className="sectionTitle">
            <h2>{t("本地语言模型", "On-device writing")} · Ollama</h2>
            <button
              className="link"
              disabled={checking}
              onClick={() => void find()}
            >
              <RefreshCw size={14} className={checking ? "spin" : ""} />
              {t("重新检测", "Refresh")}
            </button>
          </div>
          {online === false && (
            <div className="notice">
              <span>
                {t(
                  "未检测到本机 Ollama。安装并启动后即可在这里下载模型。",
                  "Start Ollama on this computer to enable model downloads.",
                )}
              </span>
              <button
                onClick={() =>
                  run(async () => {
                    await invoke("copy_text", {
                      text: "https://ollama.com/download",
                    });
                    say(t("已复制官网地址", "Download link copied"));
                  })
                }
              >
                {t("复制下载地址", "Copy link")}
              </button>
            </div>
          )}
          <div className="box modelList">
            {[...recommendations, ...extras].map(([key, name, size]) => {
              const has = local?.includes(key);
              const picked = c.connections.some(
                (x) =>
                  x.id === c.writeId && isLocalWriter(x) && x.model === key,
              );
              return card(
                key,
                name,
                has ? t("已安装 · 本机运行", "Installed · Local") : key,
                size,
                has
                  ? use(
                      picked,
                      () => edit(chooseLocal(c, key)),
                      c.writeId !== st.config.writeId,
                    )
                  : get("ollama/" + key),
                picked,
              );
            })}
            <p className="nothing">
              {t("没有匹配的本地模型", "No matching local models")}
            </p>
          </div>
        </>
      )}
      {(sources.length > 0 || writing) && (
        <>
          <div className="sectionTitle">
            <h2>{t("已配置的接口", "API models")}</h2>
            <button className="link" onClick={() => go("writingTab")}>
              {t("管理连接", "Manage APIs")}
              <ArrowUpRight size={15} />
            </button>
          </div>
          <div className="box modelList">
            {sources.map((x) => {
              const active = writing
                ? c.writeId === x.id
                : c.engine === "remote" && c.speechId === x.id;
              return card(
                x.id,
                x.name,
                x.model,
                x.protocol,
                use(
                  active,
                  () =>
                    edit(
                      writing
                        ? { writeId: x.id }
                        : { engine: "remote", speechId: x.id },
                    ),
                  writing
                    ? st.config.writeId !== x.id
                    : st.config.speechId !== x.id ||
                        st.config.engine !== "remote",
                ),
                active,
              );
            })}
            <p className="nothing">
              {query.trim()
                ? t("没有匹配的接口", "No matching connections")
                : t(
                    "在「API 连接」中添加模型后，即可在这里切换。",
                    "Add models under API connections to switch here.",
                  )}
            </p>
          </div>
        </>
      )}
      {sources.length === 0 && !writing && !filtered && !query && (
        <button className="link addRemote" onClick={() => go("writingTab")}>
          <ArrowUpRight size={14} />
          {t("连接语音识别 API", "Connect a speech API")}
        </button>
      )}
    </>
  );
}
