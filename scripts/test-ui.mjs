// Exercise the desktop UI in macOS WebKit with mocked Tauri IPC.
import { spawn } from "node:child_process";
import { createServer } from "vite";

if (process.platform !== "darwin") {
  throw new Error("The WKWebView interaction suite requires macOS and Swift.");
}

const server = await createServer({
  server: { host: "127.0.0.1", port: 5198, strictPort: true, hmr: false },
});
try {
  await server.listen();
  const result = await new Promise((resolve, reject) => {
    const child = spawn("swift", ["tests/workspace.swift"], {
      stdio: "inherit",
      timeout: 180000,
    });
    child.once("error", reject);
    child.once("exit", (code) => resolve(code ?? 1));
  });
  process.exitCode = result;
} finally {
  await server.close();
}
