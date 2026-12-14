import { execFileSync } from "node:child_process";
import { mkdirSync, copyFileSync, renameSync, rmSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { join } from "node:path";

const root = fileURLToPath(new URL("../", import.meta.url));
const mac = process.platform === "darwin";
const release = process.argv.includes("--release");
const packaging = process.argv.includes("--package");
const intel = process.argv.includes("--intel");
if (intel && !mac) throw Error("--intel is a macOS build option");
if (packaging && !release) throw Error("Only release builds can be packaged");
const triple = intel ? "x86_64-apple-darwin" : "";
const arch = intel
  ? "x86_64"
  : mac && process.arch === "x64"
    ? "x86_64"
    : process.arch;
const out = join(root, "target", triple, release ? "release" : "debug");
const run = (cmd, args, cwd = root) =>
  execFileSync(cmd, args, { cwd, stdio: "inherit" });
if (process.env.npm_execpath)
  run(process.execPath, [process.env.npm_execpath, "run", "build"]);
else
  run(
    process.platform === "win32" ? "cmd" : "pnpm",
    process.platform === "win32" ? ["/c", "pnpm", "build"] : ["build"],
  );
function build(...args) {
  run(
    "cargo",
    [
      "build",
      "--locked",
      "--manifest-path",
      join(root, "Cargo.toml"),
      "--target-dir",
      join(root, "target"),
      ...(triple ? ["--target", triple] : []),
      ...args,
      ...(release ? ["--release"] : []),
    ],
    process.env.VOICE_BUILD_CWD || root,
  );
}
build("-p", "voice", "--features", "local", "--bin", "voice-asr");
build("-p", "voice-input");
if (mac) {
  run("swiftc", [
    "-O",
    "-target",
    arch + "-apple-macosx14.0",
    "native/AppleSpeech.swift",
    "-o",
    join(out, "apple-speech"),
  ]);
  const bundle = join(out, packaging ? "package-stage" : "", "Murmink.app");
  if (packaging) rmSync(bundle, { recursive: true, force: true });
  const contents = join(bundle, "Contents");
  const bin = join(contents, "MacOS");
  const resources = join(contents, "Resources");
  for (const dir of [bin, resources]) mkdirSync(dir, { recursive: true });
  for (const name of ["voice-input", "voice-asr", "apple-speech"]) {
    // Replacing the inode keeps an already-running copy intact.
    const dest = join(bin, name);
    copyFileSync(join(out, name), dest + ".new");
    renameSync(dest + ".new", dest);
  }
  copyFileSync(join(root, "native/Info.plist"), join(contents, "Info.plist"));
  copyFileSync(
    join(root, "desktop/icons/icon.icns"),
    join(resources, "AppIcon.icns"),
  );
  copyFileSync(join(root, "LICENSE"), join(resources, "LICENSE"));
  copyFileSync(
    join(root, "packaging/NOTICES.txt"),
    join(resources, "NOTICES.txt"),
  );
  for (const helper of ["voice-asr", "apple-speech"]) {
    run("codesign", ["--force", "--sign", "-", join(bin, helper)]);
  }
  run("codesign", ["--force", "--sign", "-", bundle]);
  run("codesign", ["--verify", "--deep", "--strict", bundle]);
  console.log(bundle);
} else console.log(out);
if (packaging) {
  const { packageDesktop } = await import("./package.mjs");
  packageDesktop(mac ? join(out, "package-stage") : out, arch);
}
