import { Toggle } from "./Toggle";
import type { Config } from "./main";

export function LexiconPage({
  c,
  t,
  edit,
}: {
  c: Config;
  t: (zh: string, en: string) => string;
  edit: (patch: Partial<Config>) => void;
}) {
  return (
    <section className="box">
      <h2>{t("首选拼写", "Preferred spellings")}</h2>
      <p>
        {t(
          "每行一个人名或术语。开启后作为拼写先验发送给改写模型（最多 80 项），发音或拼写相近时优先采用。听写后纠错也会自动把同音专有名词记入这里。",
          "One name or term per line. Sent as spelling hints (up to 80) when editing so close pronunciations resolve to your terms. Corrections after dictation also add misheard terms here automatically.",
        )}
      </p>
      <Toggle
        title={t(
          "改写时作为拼写先验发送",
          "Send as spelling hints when editing",
        )}
        value={c.shareTerms}
        set={(shareTerms) => edit({ shareTerms })}
      />
      <textarea
        maxLength={4000}
        rows={12}
        value={c.dictionary}
        placeholder={"Kubernetes\nPostgreSQL\nMurmink"}
        onChange={(e) => edit({ dictionary: e.target.value })}
      />
      <small>{c.dictionary.length} / 4000</small>
    </section>
  );
}
