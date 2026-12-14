import { ChoiceMenu } from "./ChoiceMenu";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ArrowLeft,
  ChevronDown,
  Download,
  LoaderCircle,
  Search,
  Sparkles,
  Waves,
} from "lucide-react";
import {
  size,
  modelTitle,
  type Installed,
  type Model,
  type Source,
} from "./ModelSource";

type Translate = (zh: string, en: string) => string;
type Hit = { model: Model; source: Source };
type Results = { hits: Hit[]; skipped: number };
const hubs = { hf: "Hugging Face", ms: "ModelScope" };
type Hub = keyof typeof hubs;
type State = Partial<Record<Hub, Results | "loading" | "error">>;

export function languages(model: Model, t: Translate) {
  const tags = model.languages || [];
  if (model.preset)
    return t("中文、英语等 30 种语言", "30 languages incl. Chinese & English");
  if (tags.length) {
    const names = new Intl.DisplayNames([t("zh", "en")], { type: "language" });
    return tags.map((code) => names.of(code) ?? code).join(t("、", ", "));
  }
  if (model.format === "Whisper ONNX") {
    if (/\.en($|[-_])/i.test(model.name)) return t("英语", "English");
    if (/^(tiny|small|base|medium|large(-v[123])?|turbo)$/i.test(model.name))
      return t("多语言（含中英）", "Multilingual incl. Chinese & English");
  }
  if (model.repo === "zengshuishui/Qwen3-ASR-onnx")
    return t("多语言（Qwen3-ASR）", "Multilingual (Qwen3-ASR)");
  return "";
}

export function OnlineModels({
  t,
  initial,
  installed,
  installing,
  back,
  action,
}: {
  t: Translate;
  initial: string;
  installed: Installed[];
  installing: string;
  back: () => void;
  action: (hit: Hit) => React.ReactNode;
}) {
  const [query, setQuery] = useState(initial),
    [hub, setHub] = useState("all"),
    [state, update] = useState<State>({}),
    [submitted, setSubmitted] = useState("");
  const request = useRef(0);
  const [chosen, choose] = useState<Record<string, string>>({});
  const scope = (key: string) =>
    (Object.keys(hubs) as Hub[]).filter((p) => key === "all" || key === p);
  const providers = scope(hub);
  const loading = providers.some((p) => state[p] === "loading");
  const hits = providers
    .flatMap((p) => {
      const r = state[p];
      return typeof r === "object" ? r.hits : [];
    })
    .sort((a, b) => Number(!!b.model.preset) - Number(!!a.model.preset));
  // Group by display title only. Each source keeps its own download ID,
  // integrity metadata and installation status.
  const groups = new Map<string, Hit[]>();
  for (const hit of hits) {
    const name = modelTitle(hit.model);
    const list = groups.get(name) ?? [];
    list.push(hit);
    groups.set(name, list);
  }
  const local = (hit: Hit) =>
    installed.some((d) => d.model.id === (hit.model.preset || hit.model.id));
  function clear() {
    request.current++;
    update({});
    setSubmitted("");
  }
  function search(value: string, selected = hub) {
    const providers = scope(selected);
    const keyword = value.trim();
    if (!keyword || (loading && keyword === submitted && selected === hub))
      return;
    setQuery(keyword);
    setSubmitted(keyword);
    const token = ++request.current;
    const switching = keyword === submitted && selected !== hub;
    const fetch = providers.filter(
      (p) => !switching || !state[p] || typeof state[p] !== "object",
    );
    update({
      ...(switching ? state : {}),
      ...Object.fromEntries(fetch.map((p) => [p, "loading"])),
    });
    for (const provider of fetch) {
      const finish = (result: Results | "error") => {
        if (token === request.current)
          update((old) => ({ ...old, [provider]: result }));
      };
      void invoke<Results>("search_models", { provider, query: keyword })
        .then(finish)
        .catch(() => finish("error"));
    }
  }
  useEffect(() => {
    if (initial) search(initial);
    return () => {
      request.current++;
    };
  }, []);
  return (
    <>
      <div className="sectionTitle">
        <button className="link" onClick={back}>
          <ArrowLeft size={15} />
          {t("本地模型", "Local models")}
        </button>
        <small>{t("语音识别 · 在线搜索", "Speech · Online search")}</small>
      </div>
      <form
        className="catalogForm"
        onSubmit={(e) => {
          e.preventDefault();
          search(query);
        }}
      >
        <div className="search">
          <Search size={16} />
          <input
            autoFocus
            type="search"
            maxLength={90}
            aria-label={t("搜索在线模型", "Search online models")}
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              clear();
            }}
            placeholder={t("输入模型名称，如千问", "Model name, e.g. Qwen")}
          />
        </div>
        <ChoiceMenu
          title={t("模型来源", "Source")}
          value={hub}
          onChange={(value) => {
            setHub(value);
            if (
              submitted &&
              scope(value).some((p) => !state[p] || state[p] === "loading")
            )
              search(query, value);
          }}
          options={[
            { id: "all", label: t("全部来源", "All sources") },
            ...Object.entries(hubs).map(([id, label]) => ({ id, label })),
          ]}
        />
        <button className="primary" disabled={!query.trim() || loading}>
          {loading ? (
            <LoaderCircle size={15} className="spin" />
          ) : (
            <Search size={15} />
          )}
          {t("搜索", "Search")}
        </button>
      </form>
      {!submitted && (
        <div className="catalogStart box">
          <h2>{t("查找兼容的语音模型", "Find compatible speech models")}</h2>
          <p>
            {t(
              "按名称搜索 Hugging Face 和 ModelScope，或直接选择下方关键词。",
              "Search Hugging Face and ModelScope by name or choose a keyword.",
            )}
          </p>
          <div className="tools">
            {["Qwen3-ASR", "0.6B", "1.7B", "Whisper"].map((s) => (
              <button key={s} onClick={() => search(s)}>
                {s}
              </button>
            ))}
          </div>
        </div>
      )}
      {submitted && (
        <>
          <div className="sectionTitle" role="status">
            <h2>
              {loading
                ? t("正在检查模型文件…", "Checking model files…")
                : t(
                    `${groups.size} 种型号 · ${hits.length} 个来源`,
                    `${groups.size} variants · ${hits.length} sources`,
                  )}
            </h2>
            <div className="tools">
              {providers.map((p) => {
                const result = state[p];
                return (
                  <small key={p}>
                    {hubs[p]} ·{" "}
                    {typeof result === "object"
                      ? result.hits.length
                      : result === "error"
                        ? t("未连接", "Offline")
                        : "…"}
                  </small>
                );
              })}
            </div>
          </div>
          {providers.map((p) => {
            const result = state[p];
            return result === "error" ||
              (typeof result === "object" && result.skipped > 0) ? (
              <p className="warning" key={p}>
                {hubs[p]}{" "}
                {result === "error"
                  ? t("搜索失败，请重试。", "Search failed. Please retry.")
                  : t(
                      `有 ${result.skipped} 个仓库未能检查，请稍后重试。`,
                      `${result.skipped} repositories could not be checked. Try again later.`,
                    )}
              </p>
            ) : null;
          })}
          {hits.length > 0 ? (
            <div className="box modelList catalogHits">
              {Array.from(groups, ([name, choices]) => {
                const activeDownload = choices.find(
                  (h) => "hub/" + h.model.id === installing,
                );
                const hit =
                  activeDownload ||
                  choices.find((h) => h.model.id === chosen[name]) ||
                  choices.find(local) ||
                  choices[0];
                const { model: m, source } = hit;
                const langs =
                  languages(m, t) || t("未标注语言", "Languages unspecified");
                return (
                  <section className="modelRow" key={name}>
                    <i className="badge qwen">
                      {m.format === "Qwen3-ASR" ? (
                        <Sparkles size={18} />
                      ) : (
                        <Waves size={18} />
                      )}
                    </i>
                    <details className="meta">
                      <summary>
                        <span className="hitTitle">
                          <b title={name}>{name}</b>
                          <ChevronDown size={14} />
                        </span>
                        <span
                          className="hitCaption"
                          title={source.location + " · " + langs}
                        >
                          {langs}
                        </span>
                      </summary>
                      <div className="hitDetail">
                        <span>{source.location}</span>
                        <span>
                          {m.format} · {m.files} {t("个文件", "files")} ·
                          SHA-256 {m.checked}/{m.files}
                        </span>
                      </div>
                    </details>
                    <div className="modelSourceChoice">
                      {choices.length === 1 ? (
                        <span title={source.location}>{m.provider}</span>
                      ) : (
                        <ChoiceMenu
                          className="sourcePicker"
                          wide
                          title={
                            name + " · " + t("选择下载来源", "Download source")
                          }
                          value={m.id}
                          disabled={!!activeDownload}
                          onChange={(id) => choose({ ...chosen, [name]: id })}
                          options={choices.map((h) => ({
                            id: h.model.id,
                            label: [
                              h.model.provider,
                              size(h.model.bytes),
                              local(h) && t("已下载", "Installed"),
                            ]
                              .filter(Boolean)
                              .join(" · "),
                            detail: h.source.location,
                          }))}
                        >
                          <span>{m.provider}</span>
                        </ChoiceMenu>
                      )}
                      <small title={source.location}>
                        {source.location.split("/")[0]}
                        {choices.length > 1
                          ? " · " + choices.length + t(" 个来源", " sources")
                          : ""}
                      </small>
                    </div>
                    <small>{size(m.bytes)}</small>
                    {action(hit)}
                  </section>
                );
              })}
            </div>
          ) : (
            !loading &&
            providers.some((p) => state[p] !== "error") && (
              <p className="box">
                {t(
                  "未找到匹配的 ONNX 文件组合。请换个关键词或切换来源。",
                  "No matching ONNX file sets. Try another name or source.",
                )}
              </p>
            )
          )}
        </>
      )}
      <p className="catalogNote">
        <Download size={14} />
        {t(
          "仅列出文件结构匹配的 Qwen3-ASR 和 Whisper ONNX。语言信息来自模型说明或仓库标签，下载前请核对发布者。",
          "Only matching Qwen3-ASR and Whisper ONNX layouts are listed. Languages come from model cards or tags. Check the publisher before installing.",
        )}
      </p>
    </>
  );
}
