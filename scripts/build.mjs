import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, copyFileSync, renameSync, rmSync, chmodSync } from "node:fs";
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
function findMlxLibs() {
  if (!mac || intel || arch !== "arm64") return null;
  const mlxcDirs = [
    process.env.MLX_C_DIR && join(process.env.MLX_C_DIR, "lib"),
    process.env.MLX_C_DIR,
    "/opt/homebrew/opt/mlx-c/lib",
    "/usr/local/opt/mlx-c/lib",
  ].filter(Boolean);
  const mlxDirs = [
    process.env.MLX_DIR && join(process.env.MLX_DIR, "lib"),
    process.env.MLX_DIR,
    "/opt/homebrew/opt/mlx/lib",
    "/usr/local/opt/mlx/lib",
  ].filter(Boolean);
  const mlxcDir = mlxcDirs.find((d) => existsSync(join(d, "libmlxc.dylib")));
  const mlxDir = mlxDirs.find((d) => existsSync(join(d, "libmlx.dylib")));
  if (!mlxcDir || !mlxDir) return null;
  return { mlxcDir, mlxDir };
}
const mlxLibs = findMlxLibs();
build("-p", "voice", "--features", "local", "--bin", "voice-asr");
if (mlxLibs) {
  build("-p", "voice", "--features", "mlx", "--bin", "voice-asr-mlx");
}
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
  const binaries = ["voice-input", "voice-asr", "apple-speech"];
  if (mlxLibs) binaries.push("voice-asr-mlx");
  for (const name of binaries) {
    // Replacing the inode keeps an already-running copy intact.
    const dest = join(bin, name);
    copyFileSync(join(out, name), dest + ".new");
    renameSync(dest + ".new", dest);
  }
  const bundledDylibs = [];
  if (mlxLibs) {
    const mlxBundleDir = join(resources, "mlx");
    mkdirSync(mlxBundleDir, { recursive: true });
    for (const stale of ["libmlxc.dylib", "libmlx.dylib", "libjaccl.dylib", "mlx.metallib"]) {
      rmSync(join(bin, stale), { force: true });
    }
    rmSync(join(resources, "mlx.metallib"), { force: true });
    const libsToCopy = [
      [join(mlxLibs.mlxcDir, "libmlxc.dylib"), "libmlxc.dylib"],
      [join(mlxLibs.mlxDir, "libmlx.dylib"), "libmlx.dylib"],
    ];
    if (existsSync(join(mlxLibs.mlxDir, "libjaccl.dylib"))) {
      libsToCopy.push([join(mlxLibs.mlxDir, "libjaccl.dylib"), "libjaccl.dylib"]);
    }
    if (existsSync(join(mlxLibs.mlxDir, "mlx.metallib"))) {
      const dest = join(mlxBundleDir, "mlx.metallib");
      copyFileSync(join(mlxLibs.mlxDir, "mlx.metallib"), dest + ".new");
      chmodSync(dest + ".new", 0o644);
      renameSync(dest + ".new", dest);
    }
    for (const [src, name] of libsToCopy) {
      const dest = join(mlxBundleDir, name);
      copyFileSync(src, dest + ".new");
      chmodSync(dest + ".new", 0o755);
      renameSync(dest + ".new", dest);
      bundledDylibs.push(dest);
    }
    // Rewrite Homebrew absolute paths to @loader_path / @executable_path so Murmink.app is 100% self-contained.
    const rewrite = (target, from, to) => {
      try {
        execFileSync("install_name_tool", ["-change", from, to, target], {
          stdio: "ignore",
        });
      } catch {
        // Ignore if reference not present.
      }
    };
    const mlxcPath = join(mlxBundleDir, "libmlxc.dylib");
    const mlxPath = join(mlxBundleDir, "libmlx.dylib");
    const workerPath = join(bin, "voice-asr-mlx");
    run("install_name_tool", ["-id", "@loader_path/libmlxc.dylib", mlxcPath]);
    run("install_name_tool", ["-id", "@loader_path/libmlx.dylib", mlxPath]);
    rewrite(
      mlxcPath,
      join(mlxLibs.mlxDir, "libmlx.dylib"),
      "@loader_path/libmlx.dylib",
    );
    rewrite(
      mlxcPath,
      "/opt/homebrew/opt/mlx/lib/libmlx.dylib",
      "@loader_path/libmlx.dylib",
    );
    rewrite(
      workerPath,
      join(mlxLibs.mlxcDir, "libmlxc.dylib"),
      "@executable_path/../Resources/mlx/libmlxc.dylib",
    );
    rewrite(
      workerPath,
      "/opt/homebrew/opt/mlx-c/lib/libmlxc.dylib",
      "@executable_path/../Resources/mlx/libmlxc.dylib",
    );
    if (existsSync(join(mlxBundleDir, "libjaccl.dylib"))) {
      const jacclPath = join(mlxBundleDir, "libjaccl.dylib");
      run("install_name_tool", ["-id", "@loader_path/libjaccl.dylib", jacclPath]);
      rewrite(mlxPath, "@rpath/libjaccl.dylib", "@loader_path/libjaccl.dylib");
    }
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
  for (const dylib of bundledDylibs) {
    run("codesign", ["--force", "--sign", "-", dylib]);
  }
  const helpers = ["voice-asr", "apple-speech"];
  if (mlxLibs) helpers.push("voice-asr-mlx");
  for (const helper of helpers) {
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
