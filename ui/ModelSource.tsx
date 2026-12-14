import { ChoiceMenu } from "./ChoiceMenu";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ArrowRight,
  Check,
  Download,
  FileArchive,
  Layers3,
  LoaderCircle,
  X,
} from "lucide-react";

type Provider = "hf" | "ms" | "url";
export type Source = {
  provider: Provider;
  location: string;
  sha256: string;
  languages?: string[];
};
export type Model = {
  id: string;
  name: string;
  preset?: string;
  repo?: string;
  languages?: string[];
  format: string;
  provider: string;
  bytes: number | null;
  checked: number;
  files: number;
};
export type Installed = { model: Model; path: string; bytes: number };
export type Install = (
  kind: string,
  name: string,
  source?: Source,
  preset?: string,
) => Promise<void>;
type Translate = (zh: string, en: string) => string;

export function modelTitle(model: Model) {
  return model.format === "Whisper ONNX" && !/whisper/i.test(model.name)
    ? "Whisper " + model.name
    : model.name;
}
export function size(bytes: number | null) {
  if (!bytes) return "";
  return bytes >= 1e9
    ? (bytes / 1e9).toFixed(2) + " GB"
    : Math.max(1, Math.round(bytes / 1e6)) + " MB";
}
const examples = [
  ["0.6B", "csukuangfj2/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25"],
  ["1.7B", "thieunv-asilla/sherpa-onnx-qwen3-asr-1.7B-int8"],
];
export function ModelSource({
  t,
  install,
  close,
  installed,
  available,
  useExisting,
  initial,
}: {
  t: Translate;
  install: Install;
  close: () => void;
  installed: Installed[];
  available: Record<string, boolean>;
  useExisting: (engine: string, path?: string) => void;
  initial: string;
}) {
  const [provider, choose] = useState<Provider>("hf"),
    [location, write] = useState(""),
    [sha256, hash] = useState(""),
    [models, results] = useState<Model[]>([]),
    [selected, select] = useState(0),
    [error, fail] = useState(""),
    [loading, wait] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null),
    input = useRef<HTMLInputElement>(null);
  const direct = provider === "url";
  const model = models[selected];
  const existing = installed.find((d) => d.model.id === model?.id);
  const has = !!(existing || (model?.preset && available[model.preset]));
  const source = {
    provider,
    location: location.trim(),
    sha256: direct ? sha256.trim() : "",
  };
  function reset() {
    fail("");
    results([]);
    select(0);
  }
  function change(value: string) {
    reset();
    write(value);
    if (/^https:\/\//i.test(value)) {
      if (/\.(zip|tar\.bz2|tar\.gz|tgz)(\?|$)/i.test(value)) choose("url");
      else if (/^https:\/\/(www\.)?modelscope\.(cn|com)\//i.test(value))
        choose("ms");
      else if (/^https:\/\/(www\.)?(huggingface\.co|hf\.co)\//i.test(value))
        choose("hf");
      else choose("url");
    }
  }
  useEffect(() => {
    const node = dialog.current!;
    node.showModal();
    input.current?.focus();
    if (initial) change(initial);
    return () => node.close();
  }, []);
  const inspect = async (request: Source) => {
    reset();
    wait(true);
    try {
      results(await invoke<Model[]>("inspect_model", { source: request }));
    } catch (e) {
      fail(String(e));
    } finally {
      wait(false);
    }
  };
  const add = () => {
    if (!model) return;
    close();
    if (has) {
      useExisting(model.preset || "custom", existing?.path);
      return;
    }
    void install("hub/" + model.id, modelTitle(model), source, model.preset);
  };
  const options: [Provider, string][] = [
    ["hf", "Hugging Face"],
    ["ms", "ModelScope"],
    ["url", t("自定义链接", "Direct URL")],
  ];
  return (
    <dialog
      className="editor modelSource"
      ref={dialog}
      aria-labelledby="sourceTitle"
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (!loading && !model && source.location) void inspect(source);
        }}
      >
        <div className="sectionTitle">
          <h2 id="sourceTitle">{t("添加语音模型", "Add speech model")}</h2>
          <button
            type="button"
            aria-label={t("关闭", "Close")}
            className="flat"
            onClick={close}
          >
            <X size={17} />
          </button>
        </div>
        <fieldset disabled={loading}>
          <div className="tabs">
            {options.map(([id, label]) => (
              <button
                type="button"
                key={id}
                aria-pressed={provider === id}
                className={provider === id ? "current" : ""}
                onClick={() => {
                  if (provider !== id) {
                    choose(id);
                    reset();
                    write("");
                    hash("");
                    input.current?.focus();
                  }
                }}
              >
                {label}
              </button>
            ))}
          </div>
          <label>
            {direct
              ? t("模型压缩包直链", "Archive URL")
              : t("公开仓库名称或链接", "Public repository ID or URL")}
            <input
              ref={input}
              required
              autoComplete="off"
              spellCheck={false}
              maxLength={2048}
              value={location}
              onChange={(e) => change(e.target.value)}
              placeholder={
                direct
                  ? "https://example.com/model.tar.bz2"
                  : "owner/repository"
              }
            />
          </label>
          {!direct && !model && (
            <div className="exampleLinks">
              <small>{t("试试", "Try")}</small>
              {(provider === "hf"
                ? examples
                : [["0.6B / 1.7B", "zengshuishui/Qwen3-ASR-onnx"]]
              ).map(([name, repo]) => (
                <button
                  type="button"
                  className="link"
                  key={repo}
                  onClick={() => {
                    write(repo);
                    void inspect({ ...source, location: repo });
                  }}
                >
                  Qwen3-ASR {name}
                </button>
              ))}
            </div>
          )}
          {direct && (
            <label>
              {t("SHA-256 校验值（可选）", "SHA-256 checksum (optional)")}
              <input
                value={sha256}
                spellCheck={false}
                onChange={(e) => {
                  reset();
                  hash(e.target.value);
                }}
                placeholder={t(
                  "由发布者提供，64 位十六进制",
                  "64 hex digits from the publisher",
                )}
              />
            </label>
          )}
          {models.length > 1 && (
            <div className="archiveChoice">
              {t("选择模型或压缩包", "Choose model or archive")}
              <ChoiceMenu
                title={t("选择模型或压缩包", "Choose model or archive")}
                value={String(selected)}
                disabled={loading}
                onChange={(value) => select(Number(value))}
                options={models.map((m, i) => ({
                  id: String(i),
                  label: [m.name, size(m.bytes)].filter(Boolean).join(" · "),
                }))}
              />
            </div>
          )}
        </fieldset>
        {model ? (
          <div className="plan">
            <div className="modelRow">
              <i className="badge">
                {model.format === "Archive" ? (
                  <FileArchive size={18} />
                ) : (
                  <Layers3 size={18} />
                )}
              </i>
              <div className="meta">
                <b title={modelTitle(model)}>{modelTitle(model)}</b>
                <p>
                  {model.provider} ·{" "}
                  {model.format === "Archive"
                    ? t("压缩包", "Archive")
                    : model.format}
                </p>
              </div>
              <strong>
                {size(model.bytes) || t("大小未知", "Unknown size")}
              </strong>
            </div>
            <p>
              {has
                ? t(
                    "已在本机找到相同模型，无需重复下载。",
                    "Matching model already installed. ",
                  )
                : model.format === "Archive"
                  ? t(
                      "解压后检查 ONNX 文件结构。",
                      "ONNX layout checked after extraction.",
                    )
                  : t(
                      "已匹配 " + model.files + " 个模型文件。",
                      model.files + " model files matched. ",
                    )}
              {has
                ? null
                : model.checked
                  ? t(
                      model.checked + " 个文件将校验 SHA-256。",
                      "SHA-256 for " + model.checked + " files.",
                    )
                  : t(
                      "未提供校验值，请确认来源可信。",
                      "No checksum. Only install from trusted sources.",
                    )}
            </p>
          </div>
        ) : (
          <p className="sourceHint">
            {direct
              ? t(
                  "支持 HTTPS 的 ZIP、TAR.GZ 和 TAR.BZ2 压缩包，单个模型最多 6 GB。",
                  "Use HTTPS for a ZIP, TAR.GZ or TAR.BZ2 archive up to 6 GB.",
                )
              : t(
                  "仅下载公开仓库中匹配的文件。请选择 sherpa-onnx 转换版，原始 PyTorch 权重无法直接使用。",
                  "Use a public sherpa-onnx repository. Original PyTorch weights cannot be loaded.",
                )}
          </p>
        )}
        {error && (
          <p role="alert" className="warning">
            {error}
          </p>
        )}
        <div className="tools">
          <small className="grow">
            {t(
              "支持 Qwen3-ASR INT8 和 Whisper ONNX",
              "Qwen3-ASR INT8 and Whisper ONNX",
            )}
          </small>
          <button type="button" onClick={close}>
            {t("取消", "Cancel")}
          </button>
          {model ? (
            <button
              className="primary"
              key="download"
              type="button"
              onClick={add}
            >
              {has ? <Check size={15} /> : <Download size={15} />}
              {has
                ? t("使用已安装版本", "Use installed")
                : t("下载", "Download")}
            </button>
          ) : (
            <button
              type="submit"
              key="inspect"
              className="primary"
              disabled={loading || !source.location}
            >
              {loading ? (
                <LoaderCircle className="spin" size={15} />
              ) : (
                <ArrowRight size={15} />
              )}
              {loading ? t("检查中", "Checking") : t("检查模型", "Check model")}
            </button>
          )}
        </div>
      </form>
    </dialog>
  );
}
