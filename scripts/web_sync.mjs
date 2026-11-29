// Web 版の「端末をまたいで合わせる置き場」（公開 #286）の確かめ: 配る形のフォルダ（scripts/build_web.sh の出力）と、
// 置き場の約束（lensbench-gui の web_remote.rs）を手元のメモリで真似た /store/ を配り、2 つのブラウザ（別の
// IndexedDB・localStorage）で同じファイルを開いて直す。片方で書いたファイルがもう片方に届くこと、両方で直したら
// 片方の分が元の名前、もう片方の分が「（衝突 …）」の写しとして両方に残ることを確かめる。
//
//   node scripts/web_sync.mjs target/web
//
// 公開版は置き場を持たないので、試験用の口 test_file_store で URL を渡す
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { chromium } from "playwright";

const [dir = "target/web"] = process.argv.slice(2);
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm",
  ".png": "image/png", ".ttf": "font/ttf" };
// 置き場の真似: パス → { b, etag }
const store = new Map();
let gen = 0;
const server = http.createServer(async (req, res) => {
  const u = new URL(req.url, "http://x");
  if (u.pathname.startsWith("/store/")) {
    const p = u.pathname.slice("/store/".length).split("/").map(decodeURIComponent).join("/");
    const cur = store.get(p);
    const send = (status, body = "", h = {}) => res.writeHead(status, h).end(body);
    if (p === "") {
      const list = [...store.entries()].map(([path, v]) => ({ path, etag: v.etag, size: v.b.length }));
      return send(200, JSON.stringify(list), { "Content-Type": "application/json" });
    }
    if (req.method === "GET") return cur ? send(200, cur.b, { ETag: cur.etag }) : send(404);
    const im = req.headers["if-match"];
    if (req.method === "PUT") {
      const chunks = [];
      for await (const c of req) chunks.push(c);
      const create = req.headers["if-none-match"] === "*";
      if (create ? cur : !cur || cur.etag !== im) return send(412);
      const etag = `"e${++gen}"`;
      store.set(p, { b: Buffer.concat(chunks), etag });
      return send(cur ? 200 : 201, JSON.stringify({ etag }), { ETag: etag });
    }
    if (req.method === "DELETE") {
      if (!cur) return send(404);
      if (cur.etag !== im) return send(412);
      store.delete(p);
      return send(204);
    }
    return send(405);
  }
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
const url = `http://127.0.0.1:${server.address().port}/?st`;
const browser = await chromium.launch({
  args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
});
const errors = [];

async function open(tag) {
  const context = await browser.newContext({ viewport: { width: 1200, height: 800 } });
  const page = await context.newPage();
  page.on("pageerror", e => errors.push(`${tag}: pageerror: ${e}`));
  await page.goto(url);
  await page.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 });
  const lb = (f, ...a) => page.evaluate(async ([f, a]) => (await import("./lensbench_web.js"))[f](...a), [f, a]);
  return { page, lb, tag };
}
// 画面は入力が無いと描き直さないので、マウスを動かしてフレームを回しながら cond を待つ
async function until(what, b, cond, timeout = 30000, quiet = false) {
  const t = Date.now();
  for (let i = 0; Date.now() - t < timeout; i++) {
    const files = Object.fromEntries(JSON.parse(await b.lb("test_kept_files")));
    if (cond(files)) return files;
    // 置き場で変わった分は 1 分ごとに取りに行くので、試験では 2 秒ごとに急かす
    if (i % 10 === 9) await b.lb("test_sync_now");
    await b.page.mouse.move(5 + (i % 2), 5);
    await b.page.waitForTimeout(200);
  }
  if (!quiet) errors.push(`${b.tag}: ${what}: ${timeout / 1000} 秒で片付かない（${await b.lb("test_kept_files")}、置き場 ${JSON.stringify([...store.keys()])}）`);
  return Object.fromEntries(JSON.parse(await b.lb("test_kept_files")));
}
const remote = p => store.get(p)?.b.toString();

const a = await open("A");
await a.lb("test_write", "/uploads/note.txt", "v1");
await a.lb("test_file_store", "/store");
await until("A が置き場へ送る", a, () => remote("uploads/note.txt") === "v1");
const b = await open("B");
await b.lb("test_file_store", "/store");
await until("B が置き場から取る", b, f => f["/uploads/note.txt"] === "v1");
// 両方で直す（どちらかが先に送り、後の方は版が合わずに衝突になる）
await a.lb("test_write", "/uploads/note.txt", "from A");
await b.lb("test_write", "/uploads/note.txt", "from B");
const both = f => {
  const vals = Object.entries(f).filter(([k]) => k.startsWith("/uploads/note")).map(([, v]) => v).sort();
  return vals.length === 2 && vals[0] === "from A" && vals[1] === "from B";
};
for (let round = 0; round < 2; round++) {
  for (const x of [a, b]) {
    await x.lb("test_sync_now");
    await until("合わせる", x, () => false, 1000, true);
  }
}
// 画面はそれぞれのページに入力があるときだけ回るので、両方を交互に回して待つ
let fa = {}, fb = {};
for (let i = 0; i < 20 && !(both(fa) && both(fb)); i++) {
  fa = await until("A を回す", a, both, 1000, true);
  fb = await until("B を回す", b, both, 1000, true);
}
if (!both(fa)) errors.push(`A に元の名前と衝突の写しの両方が無い（${JSON.stringify(fa)}）`);
if (!both(fb)) errors.push(`B に元の名前と衝突の写しの両方が無い（${JSON.stringify(fb)}）`);
const copy = Object.keys(fa).find(k => /（.+）\.txt$/.test(k));
if (!copy) errors.push(`衝突の写しの名前が無い（${JSON.stringify(Object.keys(fa))}）`);
if (JSON.stringify(fa) !== JSON.stringify(fb)) errors.push(`A と B が揃わない: ${JSON.stringify(fa)} / ${JSON.stringify(fb)}`);
console.log("置き場:", Object.fromEntries([...store].map(([k, v]) => [k, v.b.toString()])));
await browser.close();
server.close();
if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
console.log("ok");
