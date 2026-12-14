import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Config, Status } from "./main";

// Text edits stay responsive during disk writes. Dialogs submit complete, validated
// changes separately, so an unfinished connection or its key never enters a draft.
export function useSettings(
  info: Status | undefined,
  update: (s: Status) => void,
  busy: boolean,
) {
  const [draft, setDraft] = useState<Config>();
  const [saving, setSaving] = useState(false);
  const [failure, fail] = useState("");
  const latest = useRef<Config | undefined>(undefined);
  const pending = useRef(false);
  const timer = useRef<number | undefined>(undefined);
  const queue = useRef(Promise.resolve());
  const revision = useRef(0);
  const cfg = draft ?? info?.config;
  const active = useRef(busy);
  active.current = busy;

  function persist(
    data: Config,
    keys: Record<string, string> = {},
    retryShortcut = false,
  ) {
    const token = ++revision.current;
    setSaving(true);
    const job = queue.current
      .then(async () => {
        const s = await invoke<Status>("save", {
          config: data,
          keys,
          retryShortcut,
        });
        update(s);
        if (latest.current === data) {
          latest.current = undefined;
          setDraft(undefined);
        }
        fail("");
      })
      .finally(() => {
        if (token === revision.current) {
          revision.current++;
          setSaving(false);
        }
      });
    queue.current = job.catch(() => {});
    return job;
  }

  function flush() {
    window.clearTimeout(timer.current);
    const data = latest.current;
    if (!pending.current || !data || active.current) return;
    pending.current = false;
    void persist(data).catch((e) => {
      if (latest.current !== data) return;
      pending.current = true;
      if (!active.current) fail(String(e));
    });
  }

  useEffect(() => {
    if (!busy) flush();
  }, [busy]);
  useEffect(() => {
    window.addEventListener("blur", flush);
    return () => {
      window.removeEventListener("blur", flush);
      window.clearTimeout(timer.current);
    };
  }, []);

  function edit(patch: Partial<Config>) {
    const base = latest.current ?? cfg;
    if (!base) return;
    const data = { ...base, ...patch };
    latest.current = data;
    setDraft(data);
    fail("");
    pending.current = true;
    window.clearTimeout(timer.current);
    if ("prompt" in patch || "dictionary" in patch)
      timer.current = window.setTimeout(flush, 320);
    else flush();
  }

  async function commit(patch: Partial<Config>, id?: string, key?: string) {
    const base = latest.current ?? cfg;
    if (!base) return;
    flush();
    const data = { ...base, ...patch };
    await persist(
      data,
      id && key ? { [id]: key } : {},
      !id && "shortcut" in patch,
    );
    if (latest.current === base) {
      pending.current = false;
      latest.current = undefined;
      setDraft(undefined);
    }
  }

  return { cfg, edit, commit, flush, saving, failure, revision };
}
