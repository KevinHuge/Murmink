import { getCurrentWindow } from "@tauri-apps/api/window";
import { UsagePanel } from "./Usage";
import { TransferBar, type Transfer } from "./TransferBar";
import { Keycaps, Shortcuts } from "./Shortcuts";
import { ResultPanel, type Draft, type Transcript } from "./ResultPanel";
import { modelTitle, type Install, type Installed } from "./ModelSource";
import { ModelPickers } from "./ModelPickers";
import { useSettings } from "./useSettings";
import { isLocalWriter } from "./modelChoices";
import { Library } from "./Library";
import { PromptEditor } from "./PromptEditor";
import { Connections } from "./Connections";
import { HistoryPage } from "./History";
import { LexiconPage } from "./LexiconPage";
import { SettingsPage } from "./SettingsPage";
import { Toggle } from "./Toggle";
import { History, Layers3 } from "lucide-react";
import React, { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import i18next from "i18next";
import {
  AudioLines,
  Mic,
  Settings2,
  BookOpen,
  Keyboard,
  Download,
  FileAudio2,
  LoaderCircle,
  Plug,
  ShieldCheck,
  Square,
  WandSparkles,
  X,
  AlertCircle,
} from "lucide-react";
import "./style.css";

export type Connection = {
  id: string;
  name: string;
  baseUrl: string;
  model: string;
  protocol: "openai" | "anthropic" | "transcription";
};
export type Config = {
  prompt: string;
  theme: string;
  engine: string;
  customPath: string;
  device: string;
  shortcut: string;
  hold: boolean;
  autoInsert: boolean;
  keepHistory: boolean;
  historyDays: number;
  fallbackApple: boolean;
  connections: Connection[];
  speechId: string;
  writeId: string;
  shareTerms: boolean;
  dictionary: string;
  timeout: number;
  unloadMinutes: number;
  uiLang: string;
};
type Phase = { phase: string; message: string };
export type Status = {
  customAvailable: boolean;
  appleSilicon?: boolean;
  qwenLarge: boolean;
  defaultPrompts: [string, string];
  os: string;
  hotkey: boolean;
  ready: boolean;
  warmError: string;
  qwen: boolean;

  config: Config;
  state: Phase;
  permissions: [boolean, number];
  wayland: boolean;
};
const hud = getCurrentWindow().label === "hud";
const call = (name: string) => invoke("action", { name });
const titles = {
  en: {
    idle: "Ready",
    recording: "Listening",
    recognizing: "Transcribing",
    writing: "Polishing",
    error: "Attention",
    home: "Dictation",
    speech: "Model library",
    prompt: "Rewrite prompt",
    writingTab: "Connections",
    lexicon: "Dictionary",
    history: "History",
    settings: "Preferences",
  },
  zh: {
    idle: "就绪",
    recording: "正在聆听",
    recognizing: "正在识别",
    writing: "正在整理",
    error: "需要处理",
    home: "语音输入",
    speech: "模型库",
    prompt: "改写提示词",
    writingTab: "API 连接",
    lexicon: "个人词典",
    history: "历史记录",
    settings: "偏好设置",
  },
};
const systemLang = navigator.language.startsWith("zh") ? "zh" : "en";
void i18next.init({
  lng: systemLang,
  fallbackLng: "en",
  resources: { zh: { translation: titles.zh }, en: { translation: titles.en } },
  initImmediate: false,
});
const engines: Record<string, string> = {
  apple: "Apple Speech",
  qwen: "Qwen3-ASR 0.6B",
  qwenLarge: "Qwen3-ASR 1.7B",
  custom: "Local",
  remote: "API",
};
function useEvent<T>(name: string, fn: (v: T) => void) {
  const saved = React.useRef(fn);
  saved.current = fn;
  useEffect(() => {
    const un = listen<T>(name, (e) => saved.current(e.payload));
    return () => {
      void un.then((f) => f());
    };
  }, [name]);
}
function Elapsed() {
  const [seconds, timer] = useState(0);
  useEffect(() => {
    const start = performance.now();
    const id = window.setInterval(
      () => timer(Math.floor((performance.now() - start) / 1000)),
      1000,
    );
    return () => window.clearInterval(id);
  }, []);
  return (
    <span className="elapsed">
      {Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, "0")}
    </span>
  );
}
function Levels({ small = false }: { small?: boolean }) {
  const [level, meter] = useState(0);
  useEvent<number>("level", meter);
  if (!small) return <Signal level={level} />;

  return (
    <div aria-hidden className={"bars " + (small ? "small" : "")}>
      {Array.from({ length: small ? 19 : 85 }, (_, i) => {
        const x = i / (small ? 18 : 84),
          shape =
            Math.pow(Math.sin(Math.PI * x), 1.3) *
            (0.2 + 0.8 * Math.abs(Math.sin(x * 13 + 0.6))) *
            (0.28 + 0.72 * Math.abs(Math.sin(i * 16.672)));
        return (
          <i
            key={i}
            style={{
              height:
                (small ? 3 : 4) +
                shape * (small ? 30 : 80) * (level ? 0.4 + level / 65 : 1),
              animationDelay: -0.14 * i + "s",
            }}
          />
        );
      })}
    </div>
  );
}
function Signal({ level }: { level?: number }) {
  return (
    <div className="signal">
      {[19, 34, 52, 34, 19].map((n, i) => (
        <i
          key={i}
          style={{
            height: n * (level === undefined ? 1 : 0.42 + level / 120),
            animationDelay: i * -0.28 + "s",
          }}
        />
      ))}
    </div>
  );
}
function App() {
  const [info, update] = useState<Status>(),
    [page, tab] = useState("home"),
    [writingLibrary, libraryTab] = useState(false),
    [state, set] = useState<Phase>({ phase: "idle", message: "" }),
    [draft, result] = useState<Draft>(),
    [pending, preview] = useState<Transcript>(),
    [historyRevision, bumpHistory] = useState(0),
    [usageRevision, bumpUsage] = useState(0),
    [shortcuts, showKeys] = useState(false),
    [unread, newResult] = useState(false),
    [devices, mics] = useState<string[]>([]),
    [message, say] = useState(""),
    [progress, setProgress] = useState<number>(),
    [task, setTask] = useState<Transfer>(),
    [downloads, setDownloads] = useState<Installed[]>([]);
  const recording = state.phase === "recording",
    busy = !["idle", "error"].includes(state.phase);
  const { cfg, edit, commit, flush, saving, failure, revision } = useSettings(
    info,
    (s) => update(normalized(s)),
    busy,
  );
  const lang =
    cfg?.uiLang === "en" || cfg?.uiLang === "zh" ? cfg.uiLang : systemLang;
  const t = (zh: string, en: string) => (lang === "zh" ? zh : en);
  const title = (key: string) => String(i18next.t(key, { lng: lang }));
  const normalized = (v: Status) => {
    if (!v.config.prompt?.trim()) {
      const zh =
        (v.config.uiLang === "auto" ? systemLang : v.config.uiLang) === "zh";
      v.config.prompt = v.defaultPrompts[zh ? 0 : 1];
    }
    return v;
  };
  const refresh = () => {
    const token = revision.current;
    return invoke<Status>("status")
      .then(normalized)
      .then((s) => {
        if (revision.current === token) update(s);
        set(s.state);
      })
      .catch((e) => say(String(e)));
  };
  const run = async (fn: () => Promise<unknown>) => {
    say("");
    try {
      await fn();
    } catch (e) {
      say(String(e));
      document.querySelector("main")?.scrollTo(0, 0);
    }
  };
  useEffect(() => {
    void refresh();
    const f = () => void refresh();
    window.addEventListener("focus", f);
    return () => window.removeEventListener("focus", f);
  }, []);
  useEffect(() => {
    document.documentElement.lang = lang;
    document.documentElement.dataset.theme = cfg?.theme || "dawn";
  }, [lang, cfg?.theme]);
  useEffect(() => {
    if (page !== "settings") return;
    let live = true;
    const refreshDevices = () => {
      void invoke<string[]>("devices")
        .then((names) => {
          if (live) mics([...new Set(names.filter(Boolean))]);
        })
        .catch((e) => {
          if (live) say(String(e));
        });
    };
    refreshDevices();
    window.addEventListener("focus", refreshDevices);
    return () => {
      live = false;
      window.removeEventListener("focus", refreshDevices);
    };
  }, [page]);
  useEvent<Phase>("status", (next) => {
    set(next);
    if (next.phase !== "writing") preview(undefined);
  });
  useEvent<Transcript>("transcript", preview);
  const transcript = state.phase === "writing" ? pending : undefined;

  useEvent<Draft>("draft", (d) => {
    result(d);
    newResult(page !== "home");
    void refresh();
  });
  useEvent("refresh", refresh);
  useEvent<boolean>("usage-changed", (saved) => {
    if (saved) bumpUsage((n) => n + 1);
    else
      say(
        t(
          "本次听写统计未能保存。",
          "Could not save the counters for this dictation.",
        ),
      );
  });

  useEvent<boolean>("history-changed", (ok) => {
    if (ok) bumpHistory((n) => n + 1);
    else
      say(
        t(
          "历史记录更新失败，请检查磁盘空间和文件权限。",
          "Could not update history. Check free space and file permissions.",
        ),
      );
  });
  useEvent<number>("progress", setProgress);
  const installing = task?.phase === "running" ? task.kind : "";
  const autoInstalled = React.useRef(false);
  const install: Install = async (kind, name, source, preset) => {
    if (installing) return;
    const job = { kind, name, source, preset };
    say("");
    setTask({ ...job, phase: "running" });
    setProgress(0);
    try {
      await invoke("install", { kind, source: source ?? null });
      await refresh();
      setTask({ kind, name, preset, phase: "done" });
    } catch (e) {
      const error = String(e);
      const paused = /Paused|已暂停|中断/.test(error);
      setTask({ ...job, phase: paused ? "paused" : "failed", error });
      if (!paused) {
        say(error);
        document.querySelector("main")?.scrollTo(0, 0);
      }
    }
  };
  useEffect(() => {
    if (hud || autoInstalled.current || !info || task) return;
    if (info.config.engine === "qwenLarge" && !info.qwenLarge) {
      autoInstalled.current = true;
      void install("qwenLarge", "Qwen3-ASR 1.7B");
    }
  }, [info, task]);
  useEffect(() => {
    if (hud || installing) return;
    let live = true;
    void invoke<Installed[]>("downloaded_models")
      .then((list) => {
        if (live) setDownloads(list ?? []);
      })
      .catch((e) => say(String(e)));
    return () => {
      live = false;
    };
  }, [installing]);
  useEffect(() => {
    if (hud) return;
    const shortcut = (event: KeyboardEvent) => {
      if (
        event.key === "Escape" &&
        busy &&
        !document.querySelector("dialog[open]") &&
        !event.isComposing
      ) {
        event.preventDefault();
        void call("cancel").catch((e) => say(String(e)));
        return;
      }
      if (
        !(info?.os === "macos"
          ? event.metaKey && !event.ctrlKey
          : event.ctrlKey && !event.metaKey) ||
        event.altKey ||
        event.shiftKey ||
        event.isComposing ||
        document.querySelector("dialog[open]")
      )
        return;
      if (/^Digit[1-6]$/.test(event.code)) {
        event.preventDefault();
        document
          .querySelectorAll<HTMLButtonElement>("aside nav:first-of-type button")
          [Number(event.code.slice(-1)) - 1]?.click();
        return;
      }
      if (event.code === "KeyF") {
        const search = document.querySelector<HTMLInputElement>(
          ".page-speech .search input, .page-history .search input",
        );
        if (search) {
          event.preventDefault();
          search.focus();
          search.select();
        }
      }
      if (event.key === "," || event.code === "Comma") {
        event.preventDefault();
        document
          .querySelector<HTMLButtonElement>(
            ".preferences [data-action=preferences]",
          )
          ?.click();
      }
    };
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, [info?.os, busy]);
  if (hud)
    return (
      <div className="hud" role="status">
        {recording ? (
          <Levels small />
        ) : (
          <LoaderCircle size={16} className="spin" />
        )}
        <b>{title(state.phase)}</b>
        {recording ? (
          <Elapsed />
        ) : (
          <span className="phaseLine">
            <i className={state.phase} />
          </span>
        )}
      </div>
    );
  if (!cfg || !info)
    return <div className="loading">{message || "Murmink"}</div>;
  const c = cfg,
    st = info;
  const act = (name: string) =>
    run(async () => {
      await call(name);
      await refresh();
    });
  const writer = c.connections.find((x) => x.id === c.writeId);
  const sendsText =
    !!st.config.writeId &&
    !st.config.connections.some(
      (x) => x.id === st.config.writeId && isLocalWriter(x),
    );
  const offline = !sendsText && st.config.engine !== "remote";
  const missing =
    (st.config.engine === "qwenLarge" && !st.qwenLarge) ||
    (st.config.engine === "qwen" && !st.qwen);
  const prepared = st.ready || st.config.engine === "remote";
  const tabs = [
    ["home", AudioLines],
    ["speech", Layers3],
    ["prompt", WandSparkles],
    ["writingTab", Plug],
    ["lexicon", BookOpen],
    ["history", History],
  ] as const;
  const removeModel = (item: Installed) =>
    run(async () => {
      await invoke("remove_model", { id: item.model.id });
      setDownloads((list) => list.filter((x) => x.model.id !== item.model.id));
      setTask((old) =>
        old?.phase === "done" &&
        (old.preset || old.kind.replace(/^hub\//, "")) === item.model.id
          ? undefined
          : old,
      );
      await refresh();
      say(
        t(
          `已删除 ${modelTitle(item.model)}`,
          `Removed ${modelTitle(item.model)}`,
        ),
      );
    });
  const selectSpeech = (patch: Partial<Config>) => {
    if (busy || saving) return;
    edit(patch);
  };
  const completed =
    task?.phase === "done"
      ? downloads.find(
          (d) =>
            d.model.id === (task.preset || task.kind.replace(/^hub\//, "")),
        )
      : undefined;
  const custom = downloads.find((x) => x.path === c.customPath);
  const currentEngine =
    c.engine === "custom"
      ? (custom && modelTitle(custom.model)) ||
        c.customPath.split(/[\\/]/).at(-1) ||
        "ONNX"
      : engines[c.engine];
  const go = (s: string) => {
    flush();
    if (s === "home") newResult(false);
    document.querySelector("main")?.scrollTo(0, 0);
    say("");
    if (s === "writingModels") {
      libraryTab(true);
      tab("speech");
      return;
    }
    if (s === "speech") libraryTab(installing.startsWith("ollama/"));
    tab(s);
  };
  return (
    <div className={"shell page-" + page}>
      <aside>
        <div className="brand">
          <img
            width={36}
            height={36}
            alt=""
            src={new URL("../desktop/icons/icon.png", import.meta.url).href}
          />
          Murmink
        </div>
        <nav>
          {tabs.map(([id, Icon], index) => (
            <button
              key={id}
              aria-current={id === page ? "page" : undefined}
              className={page === id ? "active" : ""}
              onClick={() => go(id)}
            >
              <Icon size={17} />
              {title(id)}
              {id === "home" && unread ? (
                <small className="unread" role="status">
                  {t("新结果", "New")}
                </small>
              ) : (
                <small className="navKey">
                  {st.os === "macos" ? "⌘" : "Ctrl+"}
                  {index + 1}
                </small>
              )}
            </button>
          ))}
        </nav>
        <div className="grow" />
        {busy && page !== "home" ? (
          <div className="sideActivity">
            <button className="flat" onClick={() => go("home")}>
              <LoaderCircle className="spin" size={14} />
              {title(state.phase)} <Elapsed key={state.phase} />
            </button>
            <button className="link" onClick={() => act("cancel")}>
              {t("取消", "Cancel")} <kbd>Esc</kbd>
            </button>
          </div>
        ) : null}
        <div className="privacy">
          <ShieldCheck size={17} />
          <div>
            <b>
              {offline
                ? t("本机处理", "On device")
                : st.config.engine === "remote"
                  ? sendsText
                    ? t("发送音频和文字", "Audio & text to API")
                    : t("发送音频", "Audio to API")
                  : t("仅发送文字", "Text to API")}
            </b>
            <p>{t("不保存录音", "No saved recordings")}</p>
          </div>
        </div>
        <nav className="preferences">
          <button disabled={busy || saving} onClick={() => showKeys(true)}>
            <Keyboard size={17} />
            {t("快捷键", "Shortcuts")}
          </button>
          <button
            data-action="preferences"
            onClick={() => go("settings")}
            aria-current={page === "settings" ? "page" : undefined}
            className={page === "settings" ? "active" : ""}
          >
            <Settings2 size={17} />
            {title("settings")}
            <small>{st.os === "macos" ? "⌘," : "Ctrl+,"}</small>
          </button>
        </nav>
      </aside>
      <div className="pane">
        <header>
          <h1>{title(page)}</h1>
          <div className="grow" />
          {page === "history" && (
            <Toggle
              title={t("保存历史记录", "Keep history")}
              value={c.keepHistory}
              set={(keepHistory) => edit({ keepHistory })}
              disabled={busy || saving}
            />
          )}
          {page === "home" && (
            <div className={"pill " + (prepared && !busy ? "ok" : "")}>
              <i />
              {busy
                ? title(state.phase)
                : prepared
                  ? t("引擎就绪", "Engine ready")
                  : t("按需加载", "On demand")}
            </div>
          )}
        </header>
        <main>
          <div
            className="wrap"
            onBlur={(e) => {
              if (e.target.tagName === "TEXTAREA") flush();
            }}
          >
            {failure && (
              <div className="notice alert" role="alert">
                <AlertCircle size={17} />
                <span>
                  {t("自动保存失败，", "Could not save settings. ")}
                  {failure}
                </span>
                <button onClick={flush} disabled={busy || saving}>
                  {t("重试", "Retry")}
                </button>
              </div>
            )}
            {message && (
              <div className="notice" role="status">
                <span>{message}</span>
                <button className="flat" onClick={() => say("")}>
                  <X size={15} />
                </button>
              </div>
            )}
            {state.phase === "error" && (
              <div className="notice alert">
                <AlertCircle size={17} />
                {state.message}
              </div>
            )}
            {st.warmError && !st.ready && (
              <div className="notice alert">
                <span>{st.warmError}</span>
                <button onClick={() => go("speech")}>{title("speech")}</button>
              </div>
            )}
            {page === "home" && missing && !installing && (
              <div className="notice">
                <Download size={16} />
                <span>
                  {t(
                    "尚未下载当前语音模型，可直接下载或前往模型库切换。",
                    "The selected speech model is not downloaded yet.",
                  )}
                </span>
                <button
                  onClick={() =>
                    void install(
                      st.config.engine,
                      engines[st.config.engine] || "Qwen3-ASR",
                    )
                  }
                >
                  {t("下载", "Install")}
                </button>
                <button className="flat" onClick={() => go("speech")}>
                  {title("speech")}
                </button>
              </div>
            )}
            {page === "home" && (
              <>
                <div
                  className={
                    "dictationTop" + (draft || transcript ? " hasDraft" : "")
                  }
                >
                  <section className={"hero " + (recording ? "live" : "")}>
                    <div
                      className={
                        "soundscape " + (busy && !recording ? "processing" : "")
                      }
                      aria-hidden="true"
                    >
                      <svg viewBox="0 0 800 180" preserveAspectRatio="none">
                        <defs>
                          <linearGradient id="wave">
                            <stop stopColor="var(--cool)" stopOpacity="0" />
                            <stop offset=".25" stopColor="var(--cool)" />
                            <stop offset=".68" stopColor="var(--mist)" />
                            <stop
                              offset="1"
                              stopColor="var(--pearl)"
                              stopOpacity="0"
                            />
                          </linearGradient>
                        </defs>
                        {Array.from({ length: 26 }, (_, i) => (
                          <path
                            key={i}
                            d={`M-20 ${93 + i * 1.4} C 105 ${56 + i * 4.1},173 ${51 + i * 2},260 ${111 - i * 2} S 395 ${27 + i * 2},470 ${79 + i * 1.9} S 613 ${125 - i * 4}, 820 ${75 + i * 1.5}`}
                            stroke="url(#wave)"
                            strokeWidth=".9"
                            fill="none"
                            opacity=".32"
                          />
                        ))}
                      </svg>
                      {recording ? <Levels /> : <Signal />}
                    </div>
                    <div className="hint">
                      {busy ? (
                        <>
                          <span>
                            {recording
                              ? t("正在聆听", "Listening")
                              : state.phase === "writing"
                                ? writer?.model || title("writing")
                                : engines[state.message] || title(state.phase)}
                          </span>{" "}
                          · <Elapsed key={state.phase} />
                        </>
                      ) : (
                        <button
                          className="flat keyHint"
                          onClick={() => showKeys(true)}
                          title={t(
                            "设置听写快捷键",
                            "Customize dictation shortcut",
                          )}
                        >
                          {st.hotkey ? (
                            <>
                              {st.config.hold
                                ? t("按住说话", "Hold to talk")
                                : t(
                                    "按一下开始，再按结束",
                                    "Press to start or stop",
                                  )}
                              <Keycaps
                                mac={st.os === "macos"}
                                value={st.config.shortcut}
                              />
                            </>
                          ) : (
                            t("设置快捷键", "Set shortcut")
                          )}
                        </button>
                      )}
                    </div>
                    <div className="tools">
                      <button
                        className="primary record"
                        disabled={
                          !recording && (saving || !!failure || busy || missing)
                        }
                        onClick={() => act("toggle")}
                      >
                        {recording ? (
                          <Square size={15} fill="currentColor" />
                        ) : busy ? (
                          <LoaderCircle className="spin" />
                        ) : (
                          <Mic size={18} />
                        )}
                        {busy
                          ? recording
                            ? t("结束录音", "Finish")
                            : title(state.phase)
                          : t("开始听写", "Start dictation")}
                      </button>
                      {busy ? (
                        <button onClick={() => act("cancel")}>
                          {t("取消", "Cancel")} <kbd>Esc</kbd>
                        </button>
                      ) : (
                        <button
                          disabled={saving || !!failure || missing}
                          onClick={() => run(() => invoke("replay"))}
                        >
                          <FileAudio2 size={16} />
                          {t("导入 WAV", "Open WAV")}
                        </button>
                      )}
                    </div>
                    <p>
                      {st.os === "linux" ||
                      !st.config.autoInsert ||
                      (st.os === "macos" && !st.permissions[0])
                        ? t(
                            "结果显示在下方，点击复制即可粘贴到其他应用。",
                            "Copy your result below to use it in another app.",
                          )
                        : t(
                            "窗口内听写仅预览。使用全局快捷键可写入其他应用。",
                            "Dictate here for a preview. Use the shortcut to insert text in other apps.",
                          )}
                    </p>
                  </section>
                  <UsagePanel lang={lang} revision={usageRevision} />
                </div>
                <ModelPickers
                  {...{ c, st, t, downloads, edit, installing }}
                  disabled={busy}
                />
                {st.os === "macos" && !st.permissions[0] && c.autoInsert && (
                  <div className="notice">
                    <ShieldCheck size={17} />
                    <span>
                      {t(
                        "允许辅助功能以写回文字，未授权时仅预览。",
                        "Enable Accessibility for automatic insertion. Preview works without it.",
                      )}
                    </span>
                    <button onClick={() => act("grant")}>
                      {t("授权", "Allow")}
                    </button>
                  </div>
                )}
                {!st.hotkey && (
                  <div className="notice alert">
                    <span>
                      {st.wayland
                        ? t(
                            "Wayland 可将系统快捷键绑定到 voice-input --toggle。",
                            "Wayland: bind a desktop shortcut to voice-input --toggle.",
                          )
                        : t(
                            "快捷键不可用，请更换组合键。",
                            "Shortcut unavailable. Choose another shortcut.",
                          )}
                    </span>
                    {!st.wayland && (
                      <button disabled={busy} onClick={() => showKeys(true)}>
                        {t("更换", "Change")}
                      </button>
                    )}
                  </div>
                )}
                <ResultPanel
                  pending={transcript}
                  retry={
                    writer && !saving && !busy && !failure
                      ? (id) => run(() => invoke("retry_edit", { id }))
                      : undefined
                  }
                  onLearned={() => void refresh()}
                  data={draft}
                  t={t}
                  clear={() => {
                    if (draft?.draft.fallback)
                      void run(() => invoke("clear_failed", { id: draft.id }));
                    result(undefined);
                  }}
                  engine={draft && engines[draft.engine]}
                />
              </>
            )}
            {page === "speech" && (
              <Library
                {...{
                  c,
                  st,
                  t,
                  go,
                  run,
                  writingLibrary,
                  say,
                  edit,
                  downloads,
                  removeModel,
                  locked: busy || saving,
                  selectSpeech,
                  installing,
                  progress,
                  install,
                }}
                pause={() => act("pause")}
              />
            )}
            {page === "prompt" && (
              <PromptEditor
                {...{ c, t, edit }}
                base={t(...st.defaultPrompts)}
              />
            )}
            {page === "writingTab" && (
              <Connections
                {...{ c, t, edit, commit }}
                saved={st.config}
                busy={saving || busy}
              />
            )}
            {page === "history" && (
              <HistoryPage
                {...{ t, c, edit, engines }}
                locked={saving || busy}
                revision={historyRevision}
                clearPreview={(entry) => {
                  if (
                    !entry ||
                    (draft?.draft.text === entry.text &&
                      draft.draft.raw === entry.raw)
                  ) {
                    result(undefined);
                    newResult(false);
                  }
                }}
              />
            )}
            {page === "lexicon" && <LexiconPage {...{ c, t, edit }} />}
            {page === "settings" && (
              <SettingsPage
                {...{
                  c,
                  st,
                  t,
                  devices,
                  busy,
                  saving,
                  currentEngine,
                  edit,
                  act,
                }}
                openShortcuts={() => showKeys(true)}
              />
            )}
          </div>
        </main>
        {shortcuts && (
          <Shortcuts
            c={c}
            st={st}
            t={t}
            close={() => showKeys(false)}
            apply={commit}
          />
        )}
        {task && (
          <TransferBar
            {...{ task, install, t }}
            activate={
              completed &&
              !busy &&
              !saving &&
              !(completed.model.preset
                ? c.engine === completed.model.preset
                : c.engine === "custom" && c.customPath === completed.path)
                ? () => {
                    selectSpeech(
                      completed.model.preset
                        ? { engine: completed.model.preset }
                        : { engine: "custom", customPath: completed.path },
                    );
                    setTask(undefined);
                  }
                : undefined
            }
            progress={progress ?? 0}
            open={() => {
              go(task.kind.startsWith("ollama/") ? "writingModels" : "speech");
              if (task.error && task.phase === "failed") say(task.error);
            }}
            pause={() => act("pause")}
            close={() => setTask(undefined)}
          />
        )}
      </div>
    </div>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
