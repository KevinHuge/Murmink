import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Keyboard, RotateCcw, X, Pencil } from "lucide-react";
import type { Config, Status } from "./main";

type T = (zh: string, en: string) => string;
export type Binding = Pick<Config, "shortcut" | "hold">;
const defaultKey = "Ctrl+Alt+Space";
const label = (key: string, mac: boolean) => {
  const names: Record<string, string> = {
    Ctrl: mac ? "⌃" : "Ctrl",
    Alt: mac ? "⌥" : "Alt",
    Shift: mac ? "⇧" : "Shift",
    Super: mac ? "⌘" : "Win",
    Cmd: mac ? "⌘" : "Win",
    ArrowRight: "→",
    ArrowLeft: "←",
    ArrowUp: "↑",
    ArrowDown: "↓",
    Enter: mac ? "↩" : "Enter",
    Comma: ",",
    Period: ".",
    Slash: "/",
    Minus: "-",
    Equal: "=",
  };
  return names[key] || key.replace(/^(Key|Digit)([A-Z0-9])$/, "$2");
};
export function Keycaps({ value, mac }: { value: string; mac: boolean }) {
  return (
    <span className="keycaps" aria-label={value}>
      {value.split("+").map((key, i) => (
        <kbd key={i}>{label(key, mac)}</kbd>
      ))}
    </span>
  );
}
export function Shortcuts({
  c,
  st,
  t,
  close,
  apply,
}: {
  c: Binding;
  st: Status;
  t: T;
  close: () => void;
  apply: (data: Binding) => Promise<void>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const { shortcut: key, hold } = c;
  const [listening, listenKeys] = useState(false),
    [error, fail] = useState(""),
    [mods, preview] = useState(""),
    [saving, setSaving] = useState(false);
  const mac = st.os === "macos",
    cmd = mac ? "⌘" : "Ctrl";
  const stop = () => {
    listenKeys(false);
    preview("");
  };
  useEffect(() => {
    const node = dialog.current!;
    node.showModal();
    return () => node.close();
  }, []);
  useEffect(() => {
    if (!listening) return;
    const onBlur = () => {
      fail("");
      stop();
    };
    window.addEventListener("blur", onBlur);
    window.addEventListener("keydown", record, true);
    window.addEventListener("keyup", record, true);
    const un = listen<string>("current-shortcut", ({ payload }) => {
      if (payload !== key) void save(payload, hold);
      fail("");
      stop();
    });
    void invoke("capture_shortcut", { active: true }).catch((e) => {
      fail(String(e));
      stop();
    });
    const timeout = window.setTimeout(onBlur, 20000);
    return () => {
      window.clearTimeout(timeout);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("keydown", record, true);
      window.removeEventListener("keyup", record, true);
      void un.then((fn) => fn());
      void invoke("capture_shortcut", { active: false }).catch(() => {});
    };
  }, [listening]);
  function record(e: KeyboardEvent) {
    if (!listening) return;
    if (e.code === "Tab") {
      fail("");
      stop();
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (e.code === "Escape") {
      fail("");
      stop();
      return;
    }
    const modifiers = [
      e.ctrlKey && "Ctrl",
      e.altKey && "Alt",
      e.shiftKey && "Shift",
      e.metaKey && "Super",
    ].filter(Boolean);
    preview(modifiers.join("+"));
    if (
      e.type === "keyup" ||
      e.repeat ||
      /^(Control|Alt|Meta|Shift|Fn)/.test(e.code)
    )
      return;
    if (!e.ctrlKey && !e.altKey && !e.metaKey) {
      fail(
        t(
          "请加上 Control、Alt 或系统修饰键。",
          "Include Control, Alt or the system modifier.",
        ),
      );
      return;
    }
    if (
      !/^(Key[A-Z]|Digit\d|F([1-9]|1[0-9]|2[0-4])|Arrow(Up|Down|Left|Right)|Space|Enter|Comma|Period|Slash|Minus|Equal)$/.test(
        e.code,
      )
    ) {
      fail(
        t(
          "请使用字母、数字、空格、方向键或功能键。",
          "Use a letter, digit, space, arrow or function key.",
        ),
      );
      return;
    }
    if (
      (mac ? e.metaKey : e.ctrlKey) &&
      !e.altKey &&
      !e.shiftKey &&
      !(mac ? e.ctrlKey : e.metaKey) &&
      /^(Key[ASCVXZQWF]|Comma|Digit[1-6])$/.test(e.code)
    ) {
      fail(
        t(
          "此组合用于导航或编辑，请换一个组合。",
          "Reserved for navigation or editing. Try another combination.",
        ),
      );
      return;
    }
    const code = e.code.replace(/^(Key|Digit)/, "");
    void save([...modifiers, code].join("+"), hold);
  }
  async function save(shortcut: string, hold: boolean) {
    stop();
    fail("");
    if (saving || (st.hotkey && shortcut === c.shortcut && hold === c.hold))
      return;
    setSaving(true);
    try {
      await apply({ shortcut, hold });
    } catch (e) {
      fail(String(e));
    } finally {
      setSaving(false);
    }
  }
  return (
    <dialog
      ref={dialog}
      className="editor shortcuts"
      aria-labelledby="shortcutTitle"
      onCancel={(e) => {
        e.preventDefault();
        if (listening) stop();
        else if (!saving) close();
      }}
    >
      <div className="row">
        <h2 id="shortcutTitle">{t("听写快捷键", "Dictation shortcut")}</h2>
        <button
          className="flat"
          disabled={saving}
          aria-label={t("关闭", "Close")}
          onClick={close}
        >
          <X size={17} />
        </button>
      </div>
      {st.wayland ? (
        <p>
          {t(
            "在系统的快捷键设置中绑定 voice-input --toggle。",
            "Bind voice-input --toggle in your system shortcuts.",
          )}
        </p>
      ) : (
        <>
          <button
            className={"keyRecorder " + (listening ? "listening" : "")}
            aria-pressed={listening}
            disabled={saving}
            onClick={() => {
              fail("");
              if (listening) stop();
              else listenKeys(true);
            }}
          >
            {listening && !mods ? (
              <Keyboard size={30} />
            ) : (
              <Keycaps value={listening ? mods : key} mac={mac} />
            )}
            <span>
              {!listening && <Pencil size={12} />}
              {listening
                ? t("按下组合键 · Esc 取消", "Press a shortcut · Esc cancels")
                : t("点击重新录入", "Click to record a shortcut")}
            </span>
          </button>
          <div className="row shortcutOptions">
            <div className="tabs">
              {[false, true].map((value) => (
                <button
                  disabled={saving}
                  key={String(value)}
                  aria-pressed={hold === value}
                  className={hold === value ? "current" : ""}
                  onClick={() => void save(key, value)}
                >
                  {value
                    ? t("按住说话", "Hold to talk")
                    : t("按键切换", "Toggle")}
                </button>
              ))}
            </div>
            <button
              className="link"
              disabled={saving}
              onClick={() => void save(defaultKey, false)}
            >
              <RotateCcw size={13} />
              {t("恢复默认", "Reset")}
            </button>
          </div>
          <p>
            {hold
              ? t(
                  "按住快捷键开始听写，松开后整理文字。",
                  "Hold to dictate, release to finish.",
                )
              : t(
                  "按一次开始听写，再按一次结束。",
                  "Press once to start, again to finish.",
                )}
          </p>
        </>
      )}
      {error && (
        <p className="warning" role="alert">
          {error}
        </p>
      )}
      <div className="shortcutGuide">
        {[
          [t("取消听写", "Cancel dictation"), "Esc"],
          [t("切换页面", "Switch pages"), cmd + "+1–6"],
          [t("搜索模型或历史", "Search models or history"), cmd + "+F"],
          [t("偏好设置", "Preferences"), cmd + "+,"],
        ].map(([text, value]) => (
          <div key={text} className="row">
            <span>{text}</span>
            <Keycaps value={value} mac={mac} />
          </div>
        ))}
      </div>
    </dialog>
  );
}
