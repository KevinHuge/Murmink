import type { Config, Connection } from "./main";

export const localBase = "http://127.0.0.1:11434/v1";

export function isLocalWriter(x: Connection) {
  return x.protocol === "openai" && x.baseUrl.replace(/\/+$/, "") === localBase;
}

export function chooseLocal(c: Config, model: string): Partial<Config> {
  const saved = c.connections.find(
    (x) => isLocalWriter(x) && x.model === model,
  );
  if (saved) return { writeId: saved.id };
  const id = crypto.randomUUID();
  return {
    writeId: id,
    connections: [
      ...c.connections,
      { id, name: model, model, baseUrl: localBase, protocol: "openai" },
    ],
  };
}
