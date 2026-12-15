import { ChoiceMenu } from "./ChoiceMenu";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Headphones, WandSparkles, CircleOff } from "lucide-react";
import type { Config, Status, Connection } from "./main";
import { modelTitle, type Installed } from "./ModelSource";
import { chooseLocal, isLocalWriter } from "./modelChoices";

type Choice = {
  icon?: React.ReactNode;
  id: string;
  label: string;
  patch: () => Partial<Config>;
};
type Group = { title: string; choices: Choice[] };

function Picker({
  title,
  icon: Icon,
  groups,
  value,
  disabled,
  edit,
  empty,
}: {
  title: string;
  icon: typeof Headphones;
  groups: Group[];
  value: string;
  disabled: boolean;
  edit: (patch: Partial<Config>) => void;
  empty: string;
}) {
  const choices = groups.flatMap((g) => g.choices);
  const selected = choices.find((x) => x.id === value);
  return (
    <ChoiceMenu
      title={title}
      className="quickPicker"
      value={value}
      groups={groups}
      disabled={disabled}
      onChange={(id) => {
        const choice = choices.find((x) => x.id === id);
        if (choice) edit(choice.patch());
      }}
    >
      <Icon aria-hidden />
      <span className="pickerText">
        <small>{title}</small>
        <b>{selected?.label ?? empty}</b>
      </span>
    </ChoiceMenu>
  );
}

function apiChoice(x: Connection): Choice {
  return {
    id: "api/" + x.id,
    label: x.name && x.name !== x.model ? x.name + " · " + x.model : x.model,
    patch: () =>
      x.protocol === "transcription"
        ? { engine: "remote", speechId: x.id }
        : { writeId: x.id },
  };
}

export function ModelPickers({
  c,
  st,
  t,
  downloads,
  edit,
  disabled,
  installing,
}: {
  c: Config;
  st: Status;
  t: (zh: string, en: string) => string;
  downloads: Installed[];
  edit: (patch: Partial<Config>) => void;
  disabled: boolean;
  installing: string;
}) {
  const [local, setLocal] = useState<string[]>([]);
  const [apple, setApple] = useState(false);
  const pulling = installing.startsWith("ollama/");
  useEffect(() => {
    if (pulling) return;
    let live = true;
    const refresh = () =>
      void invoke<string[]>("list_ollama")
        .then((names) => {
          if (live) setLocal(names ?? []);
        })
        .catch(() => {
          if (live) setLocal([]);
        });
    refresh();
    window.addEventListener("focus", refresh);
    return () => {
      live = false;
      window.removeEventListener("focus", refresh);
    };
  }, [pulling]);
  useEffect(() => {
    if (st.os !== "macos") return;
    let live = true;
    void invoke<boolean>("apple_available")
      .then((ok) => {
        if (live) setApple(ok);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [st.os]);

  const speech: Choice[] = [];
  function add(engine: string, label: string) {
    speech.push({ id: engine, label, patch: () => ({ engine }) });
  }
  if (st.qwenLarge) add("qwenLarge", "Qwen3-ASR 1.7B");
  if (st.qwen) add("qwen", "Qwen3-ASR 0.6B");
  if (
    st.os === "macos" &&
    (apple || (st.config.engine === "apple" && st.ready))
  )
    add("apple", "Apple Speech");
  function custom(path: string, label: string) {
    speech.push({
      id: "custom/" + path,
      label,
      patch: () => ({ engine: "custom", customPath: path }),
    });
  }
  for (const item of downloads)
    if (!item.model.preset) custom(item.path, modelTitle(item.model));
  if (
    c.customPath &&
    st.customAvailable &&
    !downloads.some((x) => x.path === c.customPath)
  )
    custom(c.customPath, c.customPath.split(/[\\/]/).at(-1) || "ONNX");
  const speechValue =
    c.engine === "remote"
      ? "api/" + c.speechId
      : c.engine === "custom"
        ? "custom/" + c.customPath
        : c.engine;
  const installed = c.connections.filter(isLocalWriter);
  const writers: Choice[] = installed.map(apiChoice);
  for (const model of new Set(local))
    if (!installed.some((x) => x.model === model))
      writers.push({
        id: "ollama/" + model,
        label: model,
        patch: () => chooseLocal(c, model),
      });
  const api = t("已配置的接口", "Configured APIs");
  return (
    <div className="flow">
      <Picker
        title={t("语音识别", "Recognition")}
        icon={Headphones}
        value={speechValue}
        disabled={disabled}
        edit={edit}
        empty={t("选择可用模型", "Choose a model")}
        groups={[
          { title: t("本机", "On device"), choices: speech },
          {
            title: api,
            choices: c.connections
              .filter((x) => x.protocol === "transcription")
              .map(apiChoice),
          },
        ]}
      />
      <i className="flowDivider" aria-hidden="true" />
      <Picker
        title={t("文字整理", "Writing")}
        icon={WandSparkles}
        value={c.writeId ? "api/" + c.writeId : "off"}
        disabled={disabled}
        edit={edit}
        empty={t("选择可用模型", "Choose a model")}
        groups={[
          { title: t("本机 · Ollama", "On device · Ollama"), choices: writers },
          {
            title: api,
            choices: c.connections
              .filter(
                (x) => x.protocol !== "transcription" && !isLocalWriter(x),
              )
              .map(apiChoice),
          },
          {
            title: "",
            choices: [
              {
                id: "off",
                icon: <CircleOff size={14} aria-hidden />,
                label: t("不改写", "No rewriting"),
                patch: () => ({ writeId: "" }),
              },
            ],
          },
        ]}
      />
    </div>
  );
}
