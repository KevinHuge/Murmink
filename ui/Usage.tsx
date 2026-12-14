import { memo, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Clock3, Gauge, Mic } from "lucide-react";

type Counts = { characters: number; durationMs: number; sessions: number };
type Usage = { today: Counts; total: Counts };

function duration(ms: number, zh: boolean) {
  const seconds = Math.max(ms > 0 ? 1 : 0, Math.round(ms / 1000));
  const hours = Math.floor(seconds / 3600);
  const mins = Math.floor((seconds % 3600) / 60);
  const secs = seconds % 60;
  const parts = [
    hours && hours + (zh ? " 小时" : "h"),
    mins && mins + (zh ? " 分" : "m"),
    !hours && (secs || !mins) && secs + (zh ? " 秒" : "s"),
  ];
  return parts.filter(Boolean).join(" ");
}

export const UsagePanel = memo(function UsagePanel({
  lang,
  revision,
}: {
  lang: string;
  revision: number;
}) {
  const [stats, setStats] = useState<Usage | null>();
  const [period, setPeriod] = useState<keyof Usage>("today");
  const [retry, reload] = useState(0);
  const zh = lang === "zh";
  useEffect(() => {
    let request = 0;
    let timer: number;
    function refresh() {
      const id = ++request;
      invoke<Usage>("dictation_usage").then(
        (value) => {
          if (id === request) setStats(value);
        },
        () => {
          if (id === request) setStats(null);
        },
      );
      window.clearTimeout(timer);
      const midnight = new Date();
      midnight.setHours(24, 0, 0, 100);
      timer = window.setTimeout(refresh, midnight.getTime() - Date.now());
    }
    refresh();
    window.addEventListener("focus", refresh);
    return () => {
      request++;
      window.clearTimeout(timer);
      window.removeEventListener("focus", refresh);
    };
  }, [revision, retry]);

  const data = stats?.[period];
  const format = (value: number) => value.toLocaleString(lang);
  const speed = data?.durationMs
    ? Math.round((data.characters * 60000) / data.durationMs)
    : null;
  return (
    <section className="usage" aria-labelledby="usageTitle">
      <div className="usageHeader">
        <h2 id="usageTitle">{zh ? "听写统计" : "Activity"}</h2>
        <div
          className="usagePeriod"
          role="group"
          aria-label={zh ? "统计范围" : "Period"}
        >
          {(["today", "total"] as const).map((key) => (
            <button
              key={key}
              aria-pressed={key === period}
              onClick={() => setPeriod(key)}
            >
              {key === "today"
                ? zh
                  ? "今日"
                  : "Today"
                : zh
                  ? "累计"
                  : "All time"}
            </button>
          ))}
        </div>
      </div>
      {stats === null ? (
        <div className="usageError" role="status">
          <p>{zh ? "暂时无法读取统计" : "Activity unavailable"}</p>
          <button onClick={() => reload((n) => n + 1)}>
            {zh ? "重试" : "Retry"}
          </button>
        </div>
      ) : (
        <>
          <div
            className="usageCount"
            title={
              zh
                ? "按最终文本计数，忽略空格和标点"
                : "Letters and numbers in the final text, excluding spaces and punctuation"
            }
          >
            <strong>{data ? format(data.characters) : "—"}</strong>
            <span>{zh ? "字" : "characters"}</span>
          </div>
          <dl>
            <div>
              <dt>
                <Clock3 />
                {zh ? "听写时长" : "Duration"}
              </dt>
              <dd>{data ? duration(data.durationMs, zh) : "—"}</dd>
            </div>
            <div
              title={
                zh
                  ? "总字数 ÷ 录音分钟数"
                  : "Characters per minute of recorded speech"
              }
            >
              <dt>
                <Gauge />
                {zh ? "平均速度" : "Avg. speed"}
              </dt>
              <dd>
                {speed === null
                  ? "—"
                  : format(speed) + (zh ? " 字/分" : " CPM")}
              </dd>
            </div>
            <div>
              <dt>
                <Mic />
                {zh ? "听写次数" : "Dictations"}
              </dt>
              <dd>{data ? format(data.sessions) : "—"}</dd>
            </div>
          </dl>
        </>
      )}
    </section>
  );
});
