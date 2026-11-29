// Web 版の Google Drive・OneDrive を開く・保存するの確かめ。本物のサービスには行かず、web_cloud.js の
// 偽物（globalThis.lbCloudFake、ページの中のメモリの置き場）を置いて、本体の決め方を見る:
// 開くと /cloud/ に入って開かれること、保存すると置き場の版が上がること、開いた後にほかで直されていたら上書きせず
// 「（衝突 …）」の写しを作ること、「… に保存」で新しく作ること。ログインの窓（cloud.html）は本物の ID が要るので
// ここでは見ない（手順は docs/web.md）
//
//   node scripts/web_cloud.mjs target/web
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { chromium } from "playwright";

const [dir = "target/web"] = process.argv.slice(2);
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm",
  ".png": "image/png", ".ttf": "font/ttf" };
const server = http.createServer((req, res) => {
  const u = new URL(req.url, "http://x");
  const p = path.join(dir, decodeURIComponent(u.pathname));
  const f = fs.existsSync(p) && fs.statSync(p).isDirectory() ? path.join(p, "index.html") : p;
  if (!fs.existsSync(f)) return res.writeHead(404).end();
  res.writeHead(200, {
    "Content-Type": types[path.extname(f)] ?? "application/octet-stream",
    "Cross-Origin-Opener-Policy": "same-origin",
    "Cross-Origin-Embedder-Policy": "require-corp",
  });
  fs.createReadStream(f).pipe(res);
});
await new Promise(r => server.listen(0, "127.0.0.1", r));
const browser = await chromium.launch({
  args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
});
const errors = [];
const page = await (await browser.newContext({ viewport: { width: 1200, height: 800 } })).newPage();
page.on("pageerror", e => errors.push(`pageerror: ${e}`));
// 「… に保存」はファイルの名前を聞く（既定の名前のまま受ける）
page.on("dialog", d => d.accept(d.defaultValue()));
await page.goto(`http://127.0.0.1:${server.address().port}/?st`);
await page.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 });
const lb = (f, ...a) => page.evaluate(async ([f, a]) => (await import("./lensbench_web.js"))[f](...a), [f, a]);
// 偽物の置き場: id → { p, name, parent, version, b }
const name = "P8_catalog_two.json";
const zmx = [...fs.readFileSync(`examples/projects/${name}`)];
await page.evaluate(([zmx, name]) => {
  const files = { g1: { p: "gdrive", name, parent: "f1", version: 1, b: new Uint8Array(zmx) } };
  let n = 1;
  const meta = (id) => ({ id, name: files[id].name, version: String(files[id].version), parent: files[id].parent, drive: null });
  globalThis.fakeFiles = files;
  globalThis.lbCloudFake = {
    login: async () => {},
    pick: async (p) => Object.keys(files).filter(id => files[id].p === p).slice(0, 1).map(id => ({ id, name: files[id].name, parent: files[id].parent, drive: null })),
    meta: async (_, id) => meta(id),
    get: async (_, id) => files[id].b,
    update: async (_, id, version, b) => {
      if (String(files[id].version) !== version) throw Object.assign(new Error("conflict"), { code: "conflict" });
      files[id].version += 1;
      files[id].b = b;
      return String(files[id].version);
    },
    create: async (p, parent, name, b) => {
      const id = "n" + ++n;
      files[id] = { p, name, parent: parent ?? "root", version: 1, b };
      return meta(id);
    },
  };
}, [zmx, name]);
const remote = () => page.evaluate(() => Object.fromEntries(Object.entries(globalThis.fakeFiles)
  .map(([id, f]) => [id, { p: f.p, name: f.name, parent: f.parent, version: f.version, text: new TextDecoder().decode(f.b).slice(0, 40) }])));
// 画面は入力が無いと回らないので、マウスを動かしながら待つ
async function until(what, cond, timeout = 30000) {
  const t = Date.now();
  for (let i = 0; Date.now() - t < timeout; i++) {
    const v = await cond();
    if (v) return v;
    await page.mouse.move(5 + (i % 2), 5);
    await page.waitForTimeout(200);
  }
  errors.push(`${what}: ${timeout / 1000} 秒で片付かない（${await lb("test_cloud_links")}、置き場 ${JSON.stringify(await remote())}）`);
  return null;
}
const links = async () => JSON.parse(await lb("test_cloud_links"));

if (await lb("test_cloud_open", "gdrive")) errors.push("クライアント ID が無いのに開けた");
await lb("test_cloud", "test-client", "test-client");
if (!(await lb("test_cloud_open", "gdrive"))) errors.push("開けない");
let last;
const opened = await until("開く", async () => {
  const s = JSON.parse(await lb("test_state"));
  last = s;
  return (s.file === name || s.doc === name) && name;
});
if (!opened) errors.push(`開いていない: ${JSON.stringify({ file: last?.file, doc: last?.doc, status: last?.status })}`);
const local = Object.keys(await links())[0];
console.log("開いた:", opened, local);
// 開いたプロジェクトの保存（Ctrl+S）はダウンロードにせず、元のファイルに書き戻す
let downloaded = false;
page.on("download", () => { downloaded = true; });
if (!(await lb("test_send", JSON.stringify({ op: "save", as_new: false })))) errors.push("save を送れない");
for (let i = 0; i < 15; i++) { await page.mouse.move(5 + (i % 2), 5); await page.waitForTimeout(200); }
if (downloaded) errors.push("Drive から開いたプロジェクトの保存がダウンロードになった");
if (!(await links())[local]) errors.push("保存の後に結び付きが無い");
await until("保存の後に片付く", async () => (await remote()).g1.version >= 1);
console.log("保存の後:", (await remote()).g1.version);
// 保存すると版が上がる
const v0 = (await remote()).g1.version;
await lb("test_write", local, "saved once");
await until("送る", async () => (await remote()).g1.text === "saved once" && (await remote()).g1.version === v0 + 1);
// ほかで直されてから保存すると、元を残して衝突の写しを作る
await page.evaluate(() => { const f = globalThis.fakeFiles.g1; f.version += 1; f.b = new TextEncoder().encode("edited elsewhere"); });
await lb("test_write", local, "mine");
const copy = await until("衝突の写し", async () => Object.values(await remote()).find(f => /（.+）\.json$/.test(f.name) && f.text === "mine"));
if (copy && copy.parent !== "f1") errors.push(`衝突の写しが同じフォルダに無い: ${JSON.stringify(copy)}`);
if ((await remote()).g1.text !== "edited elsewhere") errors.push("ほかで直した分が上書きされた");
// 以後はその写しに結び直す
const l2 = (await links())[local];
if (!l2 || !/（.+）\.json$/.test(l2[2])) errors.push(`写しに結び直していない: ${JSON.stringify(l2)}`);
// 「… に保存」は新しく作る
const p = await lb("test_cloud_save_path", "onedrive", "new.json");
if (!p?.startsWith("/cloud/onedrive/")) errors.push(`保存の先が違う: ${p}`);
await lb("test_write", p, "{}");
await until("新しく作る", async () => Object.values(await remote()).find(f => f.p === "onedrive" && f.name === "new.json" && f.text === "{}"));
console.log("置き場:", await remote());
// 再読み込みの後、最近使ったファイルの /cloud/... は覚えた ID で読み直して開く（中身は置き場から）
const saved = await page.evaluate(() => Object.fromEntries(Object.entries(globalThis.fakeFiles)
  .map(([id, f]) => [id, { ...f, b: [...f.b] }])));
await page.reload();
await page.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 });
await page.evaluate((saved) => {
  const files = Object.fromEntries(Object.entries(saved).map(([id, f]) => [id, { ...f, b: new Uint8Array(f.b) }]));
  const meta = (id) => ({ id, name: files[id].name, version: String(files[id].version), parent: files[id].parent, drive: null });
  globalThis.fakeFiles = files;
  globalThis.lbCloudFake = { login: async () => {}, pick: async () => [], meta: async (_, id) => meta(id), get: async (_, id) => files[id].b };
}, saved);
await lb("test_cloud", "test-client", "test-client");
if (Object.keys(await links()).length) errors.push("再読み込みの後も結び付きが残っている");
if (!(await lb("test_send", JSON.stringify({ op: "open_file", path: local })))) errors.push("open_file を送れない");
await until("読み直して開く", async () => (await links())[local]);
const l3 = (await links())[local];
if (!l3 || !/（.+）\.json$/.test(l3[2])) errors.push(`読み直した結び付きが違う: ${JSON.stringify(l3)}`);
await browser.close();
server.close();
if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
console.log("ok");
