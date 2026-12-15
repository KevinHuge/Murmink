import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  readlinkSync,
  renameSync,
  rmSync,
  writeFileSync,
  chmodSync,
} from "node:fs";
import { join, basename } from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";

const root = fileURLToPath(new URL("../", import.meta.url));
const read = (path) => readFileSync(join(root, path), "utf8");
const version = JSON.parse(read("package.json")).version;
const checks = [
  JSON.parse(read("desktop/tauri.conf.json")).version,
  ...["desktop/Cargo.toml", "crates/voice/Cargo.toml"].map(
    (p) => read(p).match(/^version\s*=\s*"([^"]+)"/m)?.[1],
  ),
  read("native/Info.plist").match(
    /CFBundleShortVersionString<\/key>\s*<string>([^<]+)/,
  )?.[1],
];
if (!/^\d+\.\d+\.\d+$/.test(version) || checks.some((x) => x !== version)) {
  throw Error(
    "Synchronize versions in package.json, Rust manifests, Tauri and Info.plist",
  );
}
if (
  process.env.VOICE_RELEASE_TAG &&
  process.env.VOICE_RELEASE_TAG !== "v" + version
)
  throw Error("Tag does not match the packaged version");
const run = (cmd, args, options = {}) =>
  execFileSync(cmd, args, { cwd: root, stdio: "inherit", ...options });
const capture = (cmd, args, options = {}) =>
  run(cmd, args, {
    stdio: ["ignore", "pipe", "inherit"],
    encoding: "utf8",
    ...options,
  }).trim();
const ensureDir = (...parts) => {
  const dir = join(...parts);
  mkdirSync(dir, { recursive: true });
  return dir;
};
const notices = (dir) => {
  copyFileSync(join(root, "LICENSE"), join(dir, "LICENSE"));
  copyFileSync(join(root, "packaging/NOTICES.txt"), join(dir, "NOTICES.txt"));
};

function verifyMac(app, arch) {
  const bins = ["voice-input", "voice-asr", "apple-speech"].map((n) => [
    n,
    join(app, "Contents/MacOS", n),
  ]);
  const mlxWorker = join(app, "Contents/MacOS/voice-asr-mlx");
  if (existsSync(mlxWorker)) {
    bins.push(["voice-asr-mlx", mlxWorker]);
    for (const lib of ["libmlxc.dylib", "libmlx.dylib", "libjaccl.dylib"]) {
      const p = join(app, "Contents/Resources/mlx", lib);
      if (existsSync(p)) bins.push([lib, p]);
    }
  }
  for (const [name, bin] of bins) {
    const actual = capture("lipo", ["-archs", bin]);
    if (actual !== arch)
      throw Error(name + " has unexpected architectures: " + actual);
    const libs = capture("otool", ["-L", bin]).split("\n").slice(1);
    for (const dep of libs) {
      if (
        !/^\s+(\/(System\/Library|usr\/lib)\/|@(loader_path|executable_path)\/)/.test(
          dep,
        )
      )
        throw Error("Unexpected external dependency in " + name + ": " + dep);
    }
  }
  run("codesign", ["--verify", "--strict", "--deep", app]);
}

function macImage(out, arch, tmp, dest) {
  const app = join(out, "Murmink.app");
  verifyMac(app, arch);
  for (const scale of [1, 2]) {
    const image = new Resvg(read("packaging/background.svg"), {
      fitTo: { mode: "zoom", value: scale },
    }).render();
    writeFileSync(
      join(tmp, scale === 1 ? "install.png" : "install@2x.png"),
      image.asPng(),
    );
  }
  const settings = join(tmp, "settings.json");
  writeFileSync(
    settings,
    JSON.stringify({
      title: "Murmink",
      format: "UDZO",
      filesystem: "HFS+",
      icon: join(root, "desktop/icons/icon.icns"),
      background: join(tmp, "install.png"),
      "icon-size": 100,
      window: {
        size: { width: 560, height: 304 },
        position: { x: 180, y: 160 },
      },
      contents: [
        { type: "file", path: app, x: 142, y: 132 },
        { type: "link", path: "/Applications", x: 418, y: 132 },
      ],
    }),
  );
  run("dmgbuild", ["-s", settings, "Murmink", dest]);
  run("hdiutil", ["verify", "-quiet", dest]);
  const mount = ensureDir(tmp, "mounted");
  run("hdiutil", [
    "attach",
    "-readonly",
    "-nobrowse",
    "-noautoopen",
    "-mountpoint",
    mount,
    dest,
  ]);
  try {
    if (readlinkSync(join(mount, "Applications")) !== "/Applications")
      throw Error("Broken Applications link");
    verifyMac(join(mount, "Murmink.app"), arch);
  } finally {
    run("hdiutil", ["detach", mount]);
  }
}

function windowsInstaller(out, tmp, dest) {
  notices(tmp);
  for (const name of ["voice-input.exe", "voice-asr.exe"]) {
    const exe = readFileSync(join(out, name));
    const pe = exe.readUInt32LE(60);
    if (
      exe.toString("ascii", 0, 2) !== "MZ" ||
      exe.readUInt16LE(pe + 4) !== 0x8664
    )
      throw Error("Expected x64 " + name);
    copyFileSync(join(out, name), join(tmp, name));
  }
  copyFileSync(join(root, "desktop/icons/icon.ico"), join(tmp, "icon.ico"));
  copyFileSync(join(root, "packaging/windows.nsi"), join(tmp, "setup.nsi"));
  run("makensis", ["/V2", "/DVERSION=" + version, "setup.nsi"], { cwd: tmp });
  renameSync(join(tmp, "setup.exe"), dest);
}

function linuxDeb(out, tmp, dest) {
  const tree = ensureDir(tmp, "root");
  const bin = ensureDir(tree, "usr/bin");
  const doc = ensureDir(tree, "usr/share/doc/voice-input");
  notices(doc);
  renameSync(join(doc, "LICENSE"), join(doc, "copyright"));
  for (const name of ["voice-input", "voice-asr"]) {
    const file = join(bin, name);
    copyFileSync(join(out, name), file);
    chmodSync(file, 0o755);
    if (!capture("file", ["-b", file]).includes("x86-64"))
      throw Error("Expected amd64 " + name);
  }
  copyFileSync(
    join(root, "desktop/icons/icon.png"),
    join(
      ensureDir(tree, "usr/share/icons/hicolor/256x256/apps"),
      "voice-input.png",
    ),
  );
  copyFileSync(
    join(root, "packaging/voice-input.desktop"),
    join(ensureDir(tree, "usr/share/applications"), "voice-input.desktop"),
  );
  writeFileSync(
    join(ensureDir(tmp, "debian"), "control"),
    "Source: voice-input\n\nPackage: voice-input\nArchitecture: amd64\n",
  );
  const shared = capture(
    "dpkg-shlibdeps",
    ["-O", "root/usr/bin/voice-input", "root/usr/bin/voice-asr"],
    { cwd: tmp },
  );
  const depends = shared.match(/^shlibs:Depends=(.+)$/m)?.[1];
  if (!depends) throw Error("Missing runtime dependencies");
  writeFileSync(
    join(ensureDir(tree, "DEBIAN"), "control"),
    [
      "Package: voice-input",
      "Version: " + version,
      "Section: utils",
      "Priority: optional",
      "Architecture: amd64",
      "Maintainer: Murmink contributors <maintainers@voice-input.invalid>",
      "Depends: " +
        depends +
        (depends.includes("libayatana-appindicator3-1")
          ? ""
          : ", libayatana-appindicator3-1"),
      "Recommends: gnome-keyring",
      "Description: Desktop dictation with optional text editing",
      "",
    ].join("\n"),
  );
  run("dpkg-deb", ["--root-owner-group", "--build", tree, dest]);
  run("dpkg-deb", ["--info", dest]);
  run("dpkg-deb", ["--contents", dest]);
}

export function packageDesktop(out, arch) {
  const suffix =
    process.platform === "darwin"
      ? "macos-" + arch + ".dmg"
      : process.platform === "win32" && arch === "x64"
        ? "windows-x64-setup.exe"
        : process.platform === "linux" && arch === "x64"
          ? "linux-amd64.deb"
          : null;
  if (!suffix) throw Error("Unsupported installer architecture");
  const releases = ensureDir(root, "target/packages", version);
  const tmp = mkdtempSync(join(releases, ".stage-"));
  const dest = join(tmp, "Murmink-" + version + "-" + suffix);
  try {
    if (process.platform === "darwin") macImage(out, arch, tmp, dest);
    else if (process.platform === "win32") windowsInstaller(out, tmp, dest);
    else linuxDeb(out, tmp, dest);
    const digest = createHash("sha256")
      .update(readFileSync(dest))
      .digest("hex");
    const name = basename(dest);
    writeFileSync(dest + ".sha256", digest + "  " + name + "\n");
    renameSync(dest, join(releases, name));
    renameSync(dest + ".sha256", join(releases, name + ".sha256"));
    const sums = readdirSync(releases)
      .filter(
        (file) =>
          (file.startsWith("Murmink-" + version + "-") ||
            file.startsWith("VoiceInput-" + version + "-")) &&
          file.endsWith(".sha256"),
      )
      .sort()
      .map((file) => readFileSync(join(releases, file), "utf8"))
      .join("");
    writeFileSync(join(tmp, "SHA256SUMS"), sums);
    renameSync(join(tmp, "SHA256SUMS"), join(releases, "SHA256SUMS"));
    console.log("Verified package:", join(releases, name));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}
