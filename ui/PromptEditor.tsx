import { useState } from "react";
import { RotateCcw } from "lucide-react";
import type { Config } from "./main";

export function PromptEditor({
  c,
  base,
  t,
  edit,
}: {
  c: Config;
  base: string;
  t: (zh: string, en: string) => string;
  edit: (patch: Partial<Config>) => void;
}) {
  // Let the user clear the field and pause before typing a replacement.
  const [blank, setBlank] = useState<string>();
  const value = blank ?? c.prompt;
  return (
    <section className="box promptEditor">
      <div className="sectionTitle">
        <h2>{t("系统提示词", "System prompt")}</h2>
        <button
          disabled={value === base}
          className="link"
          onClick={() => {
            setBlank(undefined);
            edit({ prompt: base });
          }}
        >
          <RotateCcw size={14} />
          {t("恢复默认", "Reset to default")}
        </button>
      </div>
      <textarea
        aria-label={t("系统提示词", "System prompt")}
        maxLength={6000}
        rows={10}
        value={value}
        placeholder={t(
          "留空使用默认提示词",
          "Leave blank to use the default prompt",
        )}
        onChange={(e) => {
          const text = e.target.value;
          setBlank(text.trim() ? undefined : text);
          edit({ prompt: text.trim() ? text : base });
        }}
        onBlur={() => setBlank(undefined)}
      />
      <div className="row">
        <small>
          {t(
            "转写原文会单独发送，无需填写占位符。",
            "The transcript is sent separately. No placeholder needed.",
          )}
        </small>
        <small>{value.length} / 6000</small>
      </div>
    </section>
  );
}
