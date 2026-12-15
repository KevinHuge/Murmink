import { Check, ChevronRight } from "lucide-react";
import { ChoiceMenu } from "./ChoiceMenu";
import { Keycaps } from "./Shortcuts";
import { Toggle } from "./Toggle";
import type { Config, Status } from "./main";

export function SettingsPage({
  c,
  st,
  t,
  devices,
  busy,
  saving,
  currentEngine,
  edit,
  openShortcuts,
  act,
}: {
  c: Config;
  st: Status;
  t: (zh: string, en: string) => string;
  devices: string[];
  busy: boolean;
  saving: boolean;
  currentEngine: string;
  edit: (patch: Partial<Config>) => void;
  openShortcuts: () => void;
  act: (name: string) => void;
}) {
  return (
    <>
      <section className="box">
        <div className="sectionTitle">
          <h2>{t("外观", "Appearance")}</h2>
        </div>
        <div className="skins">
          {[
            ["dawn", t("雾蓝", "Mist")],
            ["tide", t("潮汐", "Tide")],
            ["night", t("夜航", "Night")],
          ].map(([id, name]) => (
            <button
              key={id}
              aria-pressed={id === c.theme}
              onClick={() => edit({ theme: id })}
            >
              <i data-theme={id} />
              <span>{name}</span>
              {id === c.theme && <Check size={15} />}
            </button>
          ))}
        </div>
        <div className="row settingChoice">
          {t("界面语言", "Interface language")}
          <ChoiceMenu
            title={t("界面语言", "Interface language")}
            value={c.uiLang}
            onChange={(uiLang) => edit({ uiLang })}
            options={[
              { id: "auto", label: t("跟随系统", "System default") },
              { id: "zh", label: "简体中文" },
              { id: "en", label: "English" },
            ]}
          />
        </div>
      </section>
      <h2>{t("听写", "Dictation")}</h2>
      <section className="box prefGroup">
        <div className="row settingChoice">
          {t("麦克风", "Microphone")}
          <ChoiceMenu
            title={t("麦克风", "Microphone")}
            value={c.device ? "device/" + c.device : "default"}
            onChange={(value) =>
              edit({
                device:
                  value === "default" ? "" : value.slice("device/".length),
              })
            }
            options={[
              {
                id: "default",
                label: t("跟随系统", "System default"),
              },
              ...devices.map((name) => ({
                id: "device/" + name,
                label: name,
              })),
              ...(c.device && !devices.includes(c.device)
                ? [
                    {
                      id: "device/" + c.device,
                      label: c.device + t("（未连接）", " (disconnected)"),
                    },
                  ]
                : []),
            ]}
          />
        </div>
        <div className="row shortcutSetting">
          <div>
            <b>{t("听写快捷键", "Dictation shortcut")}</b>
            <p>
              {c.hold ? t("按住说话", "Hold to talk") : t("按键切换", "Toggle")}
            </p>
          </div>
          <button disabled={busy} className="flat" onClick={openShortcuts}>
            <Keycaps value={c.shortcut} mac={st.os === "macos"} />
            <ChevronRight size={14} />
          </button>
        </div>
        <Toggle
          title={t("自动写入原输入框", "Insert at original focus")}
          desc={
            st.os === "linux"
              ? t("Linux 当前只预览。", "Linux currently uses preview.")
              : t(
                  "无法确认目标时保留预览。",
                  "If focus cannot be verified, show a preview.",
                )
          }
          value={c.autoInsert}
          set={(autoInsert) => edit({ autoInsert })}
        />
      </section>
      <h2>{t("模型与连接", "Models and connections")}</h2>
      <section className="box prefGroup">
        <label>
          <div>
            {t("空闲后释放模型", "Unload when idle")}
            <p>
              {t(
                "设为 0 可让模型常驻内存。",
                "Set to 0 to keep the model loaded.",
              )}
            </p>
          </div>
          <span>
            <input
              type="number"
              min={0}
              max={1440}
              defaultValue={c.unloadMinutes}
              onBlur={(e) => {
                e.currentTarget.value = String(c.unloadMinutes);
              }}
              onChange={(e) =>
                e.target.value !== "" &&
                e.target.validity.valid &&
                edit({ unloadMinutes: e.target.valueAsNumber })
              }
            />
            {t("分钟", "min")}
          </span>
        </label>
        <label>
          {t("改写超时", "Writing timeout")}
          <span>
            <input
              type="number"
              min={1}
              max={120}
              defaultValue={c.timeout}
              onBlur={(e) => {
                e.currentTarget.value = String(c.timeout);
              }}
              onChange={(e) =>
                e.target.value !== "" &&
                e.target.validity.valid &&
                edit({ timeout: e.target.valueAsNumber })
              }
            />
            {t("秒", "sec")}
          </span>
        </label>
        {c.engine !== "remote" && (
          <div className="row">
            <span>{currentEngine}</span>
            <button
              disabled={busy || saving}
              onClick={() => act(st.ready ? "unload" : "prepare")}
            >
              {st.ready ? t("释放模型", "Unload") : t("预加载", "Load")}
            </button>
          </div>
        )}
      </section>
      <section className="footnote">
        <b>{t("隐私", "Privacy")}</b>
        <p>
          {t(
            "听写统计保存在本机。在「历史记录」可选择是否保存听写文字及保留时间。应用不保存录音，API 密钥以仅当前用户可读的本地凭据文件（0600）单独保管。第三方服务有各自的保留政策。",
            "Activity counters stay on this device. Choose whether and how long to keep transcripts under History. Audio is never saved. API keys are stored separately in a user-only (0600) local credentials file. Provider retention policies apply.",
          )}
        </p>
      </section>
    </>
  );
}
