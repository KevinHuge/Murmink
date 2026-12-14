import {
  Check,
  Download,
  LoaderCircle,
  Pause,
  Play,
  RotateCw,
  X,
  AlertCircle,
} from "lucide-react";
import type { Install, Source } from "./ModelSource";

export type Transfer = {
  kind: string;
  name: string;
  source?: Source;
  preset?: string;
  phase: "running" | "paused" | "failed" | "done";
  error?: string;
};
export function TransferBar({
  task,
  progress,
  t,
  install,
  open,
  activate,
  close,
  pause,
}: {
  task: Transfer;
  progress: number;
  t: (zh: string, en: string) => string;
  install: Install;
  open: () => void;
  activate?: () => void;
  close: () => void;
  pause: () => void;
}) {
  const { phase, name, kind, source, preset } = task;
  const running = phase === "running",
    done = phase === "done",
    failed = phase === "failed",
    verify = progress >= 100;
  const Icon = done
    ? Check
    : failed
      ? AlertCircle
      : !running
        ? Pause
        : verify
          ? LoaderCircle
          : Download;
  const message = done
    ? t("已安装", "Installed")
    : failed
      ? t("下载失败", "Failed")
      : !running
        ? t("已暂停", "Paused")
        : verify
          ? t("校验安装中", "Verifying")
          : progress
            ? progress + "%"
            : t("下载中", "Downloading");
  return (
    <div
      className="transferBar"
      role="region"
      aria-label={t("模型下载", "Download")}
    >
      <button className="transferInfo" onClick={open} title={name}>
        <Icon size={16} className={verify && running ? "spin" : ""} />
        <span>{name}</span>
        {running && (
          <progress
            aria-label={name}
            max={100}
            value={progress && !verify ? progress : undefined}
          />
        )}
        <b role="status">{message}</b>
      </button>
      {running ? (
        !verify && (
          <button aria-label={t("暂停下载", "Pause download")} onClick={pause}>
            <Pause size={15} />
          </button>
        )
      ) : (
        <>
          {done && activate && (
            <button className="useDownload" onClick={activate}>
              {t("使用", "Use")}
            </button>
          )}
          {!done && (
            <button
              aria-label={failed ? t("重试", "Retry") : t("继续下载", "Resume")}
              onClick={() => void install(kind, name, source, preset)}
            >
              {failed ? <RotateCw size={15} /> : <Play size={15} />}
            </button>
          )}
          <button aria-label={t("关闭", "Dismiss")} onClick={close}>
            <X size={15} />
          </button>
        </>
      )}
    </div>
  );
}
