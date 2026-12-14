import { useEffect, useState } from "react";
import { Check, Copy, FileText, Pencil, X } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";

export type Transcript = { text: string; recognitionMs: number };
export type LearnResult = {
  changed: boolean;
  added: string[];
  pairs: [string, string][];
  corrected: string;
};
const elapsed = (ms: number) =>
  ms < 1000 ? ms + " ms" : (ms / 1000).toFixed(1) + " s";

export type Draft = {
  id: number;
  keyMs?: number | null;
  draft: { raw: string; text: string; fallback?: string };
  engine: string;
  inserted: boolean;
  recognitionMs: number;
  writingMs: number | null;
};
export function ResultPanel({
  data,
  pending,
  retry,
  onLearned,
  clear,
  t,
  engine,
}: {
  data?: Draft;
  pending?: Transcript;
  retry?: (id: number) => void;
  onLearned?: () => void;
  clear: () => void;
  t: (zh: string, en: string) => string;
  engine?: string;
}) {
  const [original, showRaw] = useState(false),
    [copied, setCopied] = useState(""),
    [error, fail] = useState(false),
    [editing, setEditing] = useState(false),
    [edited, setEdited] = useState(""),
    [savedText, setSavedText] = useState<string>(),
    [learnNote, setLearnNote] = useState("");
  useEffect(() => {
    showRaw(false);
    setCopied("");
    fail(false);
    setEditing(false);
    setEdited("");
    setSavedText(undefined);
    setLearnNote("");
  }, [data]);
  useEffect(() => {
    if (!copied) return;
    const id = window.setTimeout(() => setCopied(""), 1500);
    return () => window.clearTimeout(id);
  }, [copied]);
  if (pending)
    return (
      <section className="box result">
        <div className="row">
          <h2>{t("原始转写", "Transcript")}</h2>
        </div>
        <article dir="auto">{pending.text}</article>
        <div className="row resultInfo">
          <small role="status">{t("正在整理…", "Editing…")}</small>
          <small>
            {t("识别", "Recognition")} {elapsed(pending.recognitionMs)}
          </small>
        </div>
      </section>
    );
  if (!data)
    return (
      <section className="box draftEmpty">
        <FileText size={17} />
        {t(
          "听写完成后，结果会显示在这里。",
          "Your transcript will appear here after dictation.",
        )}
      </section>
    );
  const { draft, recognitionMs, writingMs } = data;
  const fallbackRaw = draft.fallback ? draft.raw.trim() : "";
  const activeText = draft.fallback
    ? fallbackRaw
    : original
      ? draft.raw
      : (savedText ?? draft.text);
  const timing =
    writingMs != null && data.keyMs != null
      ? t(
          `等待密钥 ${elapsed(data.keyMs)} · 请求与校验 ${elapsed(writingMs - data.keyMs)}`,
          `Credential wait ${elapsed(data.keyMs)} · Request and validation ${elapsed(writingMs - data.keyMs)}`,
        )
      : undefined;
  const submitCorrection = async () => {
    const source = savedText ?? draft.text;
    const next = edited.trim();
    if (!next || next === source) {
      setEditing(false);
      return;
    }
    try {
      const res = await invoke<LearnResult>("learn_correction", {
        original: source,
        edited: next,
      });
      setSavedText(next);
      setEditing(false);
      if (res.added.length > 0) {
        setLearnNote(
          t(
            `已记入个人词典：${res.added.join("、")}`,
            `Added to dictionary: ${res.added.join(", ")}`,
          ),
        );
        onLearned?.();
      } else {
        setLearnNote(
          t(
            "已更新结果；未检测到新的同音专有名词。",
            "Updated; no new misheard terms detected.",
          ),
        );
      }
    } catch (e) {
      setLearnNote(String(e));
    }
  };
  return (
    <section className="box result">
      <div className="row">
        {draft.fallback ? (
          <h2>{t("整理未完成", "Editing failed")}</h2>
        ) : draft.text === draft.raw ? (
          <h2>{t("本次结果", "Latest result")}</h2>
        ) : (
          <div className="tabs">
            {[false, true].map((raw) => (
              <button
                key={String(raw)}
                aria-pressed={raw === original}
                className={raw === original ? "current" : ""}
                onClick={() => {
                  setEditing(false);
                  showRaw(raw);
                }}
              >
                {raw ? t("原始转写", "Transcript") : t("整理结果", "Edited")}
              </button>
            ))}
          </div>
        )}
        <div className="tools">
          {draft.fallback ? (
            <>
              {fallbackRaw && (
                <button
                  className="link copyResult"
                  onClick={async () => {
                    try {
                      await invoke("copy_text", { text: fallbackRaw });
                      setCopied(fallbackRaw);
                      fail(false);
                    } catch {
                      fail(true);
                    }
                  }}
                >
                  {copied === fallbackRaw ? (
                    <>
                      <Check size={14} />
                      {t("已复制原文", "Copied")}
                    </>
                  ) : (
                    <>
                      <Copy size={14} />
                      {t("复制原文", "Copy transcript")}
                    </>
                  )}
                </button>
              )}
              <button
                className="retryEdit"
                disabled={!retry}
                onClick={() => retry?.(data.id)}
              >
                {t("重新整理", "Retry edit")}
              </button>
            </>
          ) : (
            <>
              {!original && !editing && (
                <button
                  className="link learnCorrection"
                  onClick={() => {
                    setEdited(savedText ?? draft.text);
                    setLearnNote("");
                    setEditing(true);
                  }}
                >
                  <Pencil size={13} />
                  {t("纠错学习", "Correct")}
                </button>
              )}
              <button
                className="link copyResult"
                onClick={async () => {
                  try {
                    await invoke("copy_text", { text: activeText });
                    setCopied(activeText);
                    fail(false);
                  } catch {
                    fail(true);
                  }
                }}
              >
                {copied === activeText ? (
                  <>
                    <Check size={14} />
                    {t("已复制", "Copied")}
                  </>
                ) : (
                  <>
                    <Copy size={14} />
                    {t("复制", "Copy")}
                  </>
                )}
              </button>
            </>
          )}
          <button
            className="flat"
            title={t("清除结果", "Clear result")}
            aria-label={t("清除结果", "Clear result")}
            onClick={clear}
          >
            <X size={15} />
          </button>
        </div>
      </div>
      {editing ? (
        <div className="correctBox">
          <textarea
            dir="auto"
            rows={3}
            value={edited}
            onChange={(e) => setEdited(e.target.value)}
            onKeyDown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                e.preventDefault();
                void submitCorrection();
              } else if (e.key === "Escape") {
                e.preventDefault();
                setEditing(false);
              }
            }}
          />
          <div className="tools">
            <button className="primary" onClick={() => void submitCorrection()}>
              {t("保存并学习", "Save & learn")}
            </button>
            <button className="flat" onClick={() => setEditing(false)}>
              {t("取消", "Cancel")}
            </button>
          </div>
        </div>
      ) : (
        (!draft.fallback || fallbackRaw) && (
          <article dir="auto">{activeText}</article>
        )
      )}
      {learnNote && (
        <p className="learnNote" role="status">
          {learnNote}
        </p>
      )}
      {error && (
        <p role="alert">
          {t(
            "复制失败，可选中文字手动复制。",
            "Select the text to copy it manually.",
          )}
        </p>
      )}
      {draft.fallback && (
        <p className="warning">
          {draft.fallback === "Unexpected response length"
            ? t("模型返回的文本长度异常。", "Unexpected response length.")
            : draft.fallback === "Model answered instead of editing"
              ? t(
                  "模型回答了口述内容而非整理文本。",
                  "Model answered instead of editing.",
                )
              : draft.fallback === "Repeated output loop"
                ? t(
                    "模型输出出现异常重复。",
                    "Model entered a repetition loop.",
                  )
                : draft.fallback}{" "}
          {t(
            "可用当前文字模型重试，无需重新录音。",
            "Retry with the selected writing model without recording again.",
          )}
        </p>
      )}
      <div className="row resultInfo">
        <small>
          {engine} ·{" "}
          {draft.fallback
            ? t("未写入", "Not inserted")
            : data.inserted
              ? t("已请求写入", "Insertion requested")
              : t("仅预览", "Preview")}
        </small>
        {recognitionMs != null && (
          <small title={timing}>
            {t("识别", "Recognition")} {elapsed(recognitionMs)}
            {writingMs != null && (
              <>
                {" "}
                · {t("整理", "Editing")} {elapsed(writingMs)}
              </>
            )}
          </small>
        )}
      </div>
    </section>
  );
}
