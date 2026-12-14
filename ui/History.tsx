import { ChoiceMenu } from "./ChoiceMenu";
import { useState, useEffect, useRef, Fragment } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Check, Copy, History, Search, Trash2 } from "lucide-react";
import type { Config } from "./main";

type Entry = {
  id: number;
  created: number;
  text: string;
  raw: string;
  engine: string;
  fallback: boolean;
};
type Page = { rows: Entry[]; more: boolean };
type T = (zh: string, en: string) => string;
type Action =
  | { type: "remove"; entry: Entry }
  | { type: "clear" }
  | { type: "shorten"; days: number };

function Item({
  entry,
  t,
  model,
  remove,
  query,
}: {
  entry: Entry;
  t: T;
  model: string;
  remove: () => void;
  query: string;
}) {
  const [raw, showRaw] = useState(false);
  const [copy, setCopy] = useState("");
  useEffect(() => {
    const term = query.trim().toLowerCase();
    showRaw(
      !entry.text.toLowerCase().includes(term) &&
        entry.raw.toLowerCase().includes(term),
    );
  }, [query, entry]);
  useEffect(() => {
    if (!copy) return;
    const timer = window.setTimeout(() => setCopy(""), 1600);
    return () => window.clearTimeout(timer);
  }, [copy]);
  const date = new Date(entry.created * 1000);
  const text = raw ? entry.raw : entry.text;
  return (
    <article className="historyEntry">
      <div className="tools">
        <time dateTime={date.toISOString()}>
          {date.toLocaleTimeString([], {
            hour: "2-digit",
            minute: "2-digit",
            hour12: false,
          })}
        </time>
        <small>{model}</small>
        {entry.fallback && (
          <small className="fallbackLabel">
            {t("已保留原文", "Original kept")}
          </small>
        )}
        <div className="grow" />
        {entry.raw !== entry.text && (
          <button
            className="link showOriginal"
            aria-pressed={raw}
            onClick={() => {
              setCopy("");
              showRaw(!raw);
            }}
          >
            {raw
              ? t("查看整理结果", "Show edited")
              : t("查看原文", "Show original")}
          </button>
        )}
        <button
          className="flat copyEntry"
          aria-label={t("复制", "Copy")}
          title={t("复制", "Copy")}
          onClick={async () => {
            try {
              await invoke("copy_text", { text });
              setCopy("ok");
            } catch {
              setCopy("failed");
            }
          }}
        >
          {copy === "ok" ? <Check size={15} /> : <Copy size={15} />}
        </button>
        <button
          className="flat removeEntry"
          title={t("删除", "Delete")}
          aria-label={t("删除", "Delete")}
          onClick={remove}
        >
          <Trash2 size={15} />
        </button>
      </div>
      <div className="historyText" dir="auto">
        {text}
      </div>
      {copy === "failed" && (
        <small role="alert">
          {t(
            "复制失败，请选中文字手动复制。",
            "Select the text to copy it manually.",
          )}
        </small>
      )}
    </article>
  );
}

export function HistoryPage({
  t,
  c,
  edit,
  revision,
  engines,
  clearPreview,
  locked,
}: {
  t: T;
  c: Config;
  edit: (p: Partial<Config>) => void;
  revision: number;
  engines: Record<string, string>;
  clearPreview: (entry?: Entry) => void;
  locked: boolean;
}) {
  const [query, search] = useState("");
  const [page, setPage] = useState<Page>({ rows: [], more: false });
  const [loading, load] = useState(true);
  const [error, fail] = useState("");
  const [action, ask] = useState<Action>();
  const [deleting, wait] = useState(false);
  const [reload, refresh] = useState(0);
  const [dialogError, setDialogError] = useState("");
  const dialog = useRef<HTMLDialogElement>(null);
  const request = useRef(0);
  const fetchPage = async (before: number | null) => {
    const current = ++request.current;
    load(true);
    fail("");
    try {
      const data = await invoke<Page>("history_page", { query, before });
      if (current === request.current)
        setPage((old) =>
          before === null
            ? data
            : { ...data, rows: [...old.rows, ...data.rows] },
        );
    } catch (e) {
      if (current === request.current) fail(String(e));
    } finally {
      if (current === request.current) load(false);
    }
  };
  useEffect(() => {
    load(true);
    if (!query) {
      void fetchPage(null);
      return () => {
        request.current++;
      };
    }
    const timer = window.setTimeout(() => void fetchPage(null), 150);
    return () => {
      request.current++;
      window.clearTimeout(timer);
    };
  }, [query, revision, reload, c.historyDays]);
  useEffect(() => {
    if (action) {
      setDialogError("");
      dialog.current?.showModal();
    }
  }, [action]);
  const confirm = async () => {
    if (!action || deleting) return;
    wait(true);
    try {
      if (action.type === "shorten") edit({ historyDays: action.days });
      else {
        if (action.type === "clear") await invoke("clear_history");
        else await invoke("delete_history", { id: action.entry.id });
        clearPreview(action.type === "remove" ? action.entry : undefined);
        refresh((n) => n + 1);
      }
      ask(undefined);
    } catch (e) {
      setDialogError(String(e));
    } finally {
      wait(false);
    }
  };
  const today = new Date(),
    yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  const day = (row: Entry) => {
    const date = new Date(row.created * 1000);
    if (date.toDateString() === today.toDateString()) return t("今天", "Today");
    if (date.toDateString() === yesterday.toDateString())
      return t("昨天", "Yesterday");
    return date.toLocaleDateString(t("zh-CN", "en"), {
      year: "numeric",
      month: "short",
      day: "numeric",
    });
  };
  const retention = (days: number) =>
    days
      ? t("最近 " + days + " 天", "Last " + days + " days")
      : t("一直保留", "Keep forever");
  return (
    <>
      <div className="tools historyToolbar">
        <label className="search">
          <Search size={16} />
          <input
            type="search"
            aria-label={t("搜索历史记录", "Search history")}
            placeholder={t(
              "搜索原文或整理结果",
              "Search transcripts and edits",
            )}
            value={query}
            onChange={(e) => search(e.target.value)}
          />
        </label>
        <ChoiceMenu
          title={t("保留时间", "Retention")}
          value={String(c.historyDays)}
          disabled={locked}
          options={[7, 30, 0].map((n) => ({
            id: String(n),
            label: retention(n),
          }))}
          onChange={(value) => {
            const days = Number(value);
            if (days && (!c.historyDays || days < c.historyDays))
              ask({ type: "shorten", days });
            else edit({ historyDays: days });
          }}
        />
        <button
          className="flat clearHistory"
          disabled={loading || !page.rows.length || !!query.trim()}
          onClick={() => ask({ type: "clear" })}
        >
          <Trash2 size={15} />
          {t("清空", "Clear all")}
        </button>
      </div>
      <p className="historyNote">
        {!c.keepHistory
          ? t(
              "已暂停记录。已有内容仍按保留时间自动清理。",
              "History is off. Existing entries still follow the retention period.",
            )
          : t(
              "仅在本机保存听写文字，不保存录音或导入文件。",
              "Only dictated text is saved on this device. Recordings and file imports are excluded.",
            )}
      </p>
      {error && (
        <div className="notice alert" role="alert">
          <span>{error}</span>
          <button onClick={() => refresh((n) => n + 1)}>
            {t("重试", "Retry")}
          </button>
        </div>
      )}
      {!error && !page.rows.length && !loading && (
        <div className="historyEmpty">
          <History size={27} />
          <h2>
            {query
              ? t("没有匹配的记录", "No matches")
              : c.keepHistory
                ? t("还没有听写记录", "No dictations yet")
                : t("历史记录已关闭", "History is off")}
          </h2>
          <p>
            {query
              ? t("试试其他关键词。", "Try another search.")
              : c.keepHistory
                ? t(
                    "下次听写完成后，可以在这里回看和复制。",
                    "Your next dictation will appear here.",
                  )
                : t(
                    "开启后，转写原文和整理结果只保存在这台设备上。",
                    "Turn on history to keep transcripts and edits on this device.",
                  )}
          </p>
        </div>
      )}
      <div className="historyList" aria-busy={loading}>
        {page.rows.map((entry, i) => (
          <Fragment key={entry.id}>
            {(!i || day(page.rows[i - 1]) !== day(entry)) && (
              <h2>{day(entry)}</h2>
            )}
            <Item
              {...{ entry, t, query }}
              model={engines[entry.engine] || entry.engine}
              remove={() => ask({ type: "remove", entry })}
            />
          </Fragment>
        ))}
      </div>
      {page.more && (
        <button
          className="link"
          disabled={loading}
          onClick={() => void fetchPage(page.rows.at(-1)!.id)}
        >
          {t("加载更早的记录", "Load older entries")}
        </button>
      )}
      {action && (
        <dialog
          ref={dialog}
          className="editor removeDialog historyDialog"
          aria-labelledby="historyTitle"
          onCancel={(e) => {
            if (deleting) e.preventDefault();
            else ask(undefined);
          }}
        >
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void confirm();
            }}
          >
            <h2 id="historyTitle">
              {action.type === "clear"
                ? t("清空全部历史记录？", "Clear all history?")
                : action.type === "shorten"
                  ? t("缩短保留时间？", "Shorten retention?")
                  : t("删除这条记录？", "Delete this entry?")}
            </h2>
            <p>
              {action.type === "shorten"
                ? t(
                    "超过 " + action.days + " 天的记录会被永久删除。",
                    "Entries older than " +
                      action.days +
                      " days will be permanently deleted.",
                  )
                : t(
                    "原文与整理结果将一起删除，无法恢复。听写统计不受影响。",
                    "This permanently deletes both versions. Activity counters stay unchanged.",
                  )}
            </p>
            {dialogError && <p role="alert">{dialogError}</p>}
            <div className="tools">
              <button
                type="button"
                disabled={deleting}
                onClick={() => ask(undefined)}
              >
                {t("取消", "Cancel")}
              </button>
              <button type="submit" disabled={deleting} className="danger">
                {action.type === "clear"
                  ? t("全部清空", "Clear all")
                  : action.type === "shorten"
                    ? t("确认缩短", "Shorten")
                    : t("删除", "Delete")}
              </button>
            </div>
          </form>
        </dialog>
      )}
    </>
  );
}
