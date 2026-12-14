import { readFileSync, writeFileSync } from "node:fs";
import { Resvg } from "@resvg/resvg-js";
const dir = "desktop/icons/";
const master = readFileSync(dir + "app-master.png").toString("base64");
const source = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 1254 1254" width="1254" height="1254"><defs><clipPath id="tile"><path d="M436 141 H808 C1029 141 1121 233 1121 454 V818 C1121 1039 1029 1131 808 1131 H436 C215 1131 123 1039 123 818 V454 C123 233 215 141 436 141Z"/></clipPath></defs><image clip-path="url(#tile)" width="1254" height="1254" xlink:href="data:image/png;base64,${master}"/></svg>`;
const template = new Resvg(readFileSync(dir + "menubar.svg"), {
  fitTo: { mode: "zoom", value: 2 },
}).render();
if (
  !template.pixels.some((p, i) => i % 4 === 3 && p === 255) ||
  template.pixels.some((p, i) => i % 4 !== 3 && p !== 0) ||
  template.pixels[3] !== 0
)
  throw new Error("Expected black template artwork on transparent background");
writeFileSync(dir + "menubar.png", template.asPng());
const png = (width) =>
  new Resvg(source, { fitTo: { mode: "width", value: width } })
    .render()
    .asPng();
const app = png(256);
writeFileSync(dir + "icon.png", app);
const ico = Buffer.from("00000100010000000000010020000000000016000000", "hex");
ico.writeUInt32LE(app.length, 14);
writeFileSync(dir + "icon.ico", Buffer.concat([ico, app]));
const images = [
  [16, "icp4"],
  [32, "icp5"],
  [64, "icp6"],
  [128, "ic07"],
  [256, "ic08"],
  [512, "ic09"],
  [1024, "ic10"],
].map(([size, type]) => {
  const bytes = png(size);
  const header = Buffer.from(type + "0000");
  header.writeUInt32BE(8 + bytes.length, 4);
  return Buffer.concat([header, bytes]);
});
const bundle = Buffer.concat([Buffer.from("icns0000"), ...images]);
bundle.writeUInt32BE(bundle.length, 4);
writeFileSync(dir + "icon.icns", bundle);
