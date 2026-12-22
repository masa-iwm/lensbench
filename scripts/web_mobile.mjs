// Web 版をモバイルの端末の真似で開いて確かめる（公開 #279）: 配る形のフォルダ（scripts/build_web.sh の出力）を配り、
// Playwright の端末の真似（画面の大きさ・タッチ・名乗り）で開いて、起動までの時間・計算の Worker の版（スレッドあり・なし）・
// メモリを出し、狭い画面ではパネルを 1 枚ずつ出すこと、下のタブをタップするとパネルが替わること、レイアウト図を
// 2 本指で広げると拡大し、1 本指で何も無い所をドラッグすると動くことを確かめ、端末ごとに画面を撮る。
//
//   node scripts/web_mobile.mjs target/web out-dir
//
// DEVICES に端末の名前（Playwright の devices、カンマ区切り）。既定は Pixel 7・iPhone 13・iPad (gen 7)。
// BROWSER=webkit で WebKit（入っていれば。iPhone・iPad の真似は WebKit が本物に近い）。既定は Chromium
// 実機（iOS Safari・Android Chrome）の確かめはこれと別（docs/web.md の「モバイル」）
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { chromium, webkit, devices } from "playwright";

const [dir = "target/web", out = "web-mobile"] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm",
  ".png": "image/png", ".ttf": "font/ttf" };
const server = http.createServer((req, res) => {
  const p = path.join(dir, decodeURIComponent(new URL(req.url, "http://x").pathname));
  const f = fs.existsSync(p) && fs.statSync(p).isDirectory() ? path.join(p, "index.html") : p;
  if (!fs.existsSync(f)) {
    res.writeHead(404).end();
    return;
  }
  const h = { "Content-Type": types[path.extname(f)] ?? "application/octet-stream" };
  if (process.env.HEADERS !== "0") {
    h["Cross-Origin-Opener-Policy"] = "same-origin";
    h["Cross-Origin-Embedder-Policy"] = "require-corp";
  }
  res.writeHead(200, h);
  fs.createReadStream(f).pipe(res);
});
await new Promise(r => server.listen(0, "127.0.0.1", r));
const url = `http://127.0.0.1:${server.address().port}/${process.env.ST ? "?st" : ""}`;
const names = (process.env.DEVICES ?? "Pixel 7,iPhone 13,iPad (gen 7)").split(",").map(s => s.trim());
const engine = process.env.BROWSER === "webkit" ? webkit : chromium;
const browser = await engine.launch(engine === chromium
  ? { args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"] }
  : {});
const errors = [];
const report = [];

for (const name of names) {
  const dev = devices[name];
  if (!dev) {
    errors.push(`端末の名前が無い: ${name}`);
    continue;
  }
  // Chromium で iPhone・iPad を真似るときは defaultBrowserType を無視する（名乗り・大きさ・タッチだけ真似る）
  // Chromium の端末の真似は devicePixelContentBoxSize に真似た倍率を掛けないので、eframe の canvas が CSS の大きさのまま
  // 画面だけ倍率分大きく描かれる（実機では起きない）。Chromium では倍率 1 で真似る
  const { defaultBrowserType: _, ...opts } = dev;
  if (engine === chromium) opts.deviceScaleFactor = 1;
  const context = await browser.newContext({ ...opts, locale: "ja-JP" });
  const page = await context.newPage();
  const tag = `${name}: `;
  page.on("pageerror", e => errors.push(`${tag}pageerror: ${e}${process.env.STACK ? "\n" + e.stack : ""}`));
  const onConsole = where => m => {
    if (m.type() === "error" || /panicked/.test(m.text())) errors.push(`${tag}${where}console: ${m.text()}`);
  };
  page.on("console", onConsole(""));
  // 計算の Web Worker の panic もここに出す
  page.on("worker", w => w.on("console", onConsole("worker ")));
  const state = () => page.evaluate(async () => JSON.parse((await import("./lensbench_web.js")).test_state()));
  async function settle(what, cond, timeout = 120000) {
    const t = Date.now();
    let s;
    let calm = 0;
    while (Date.now() - t < timeout) {
      s = await state().catch(() => ({}));
      calm = s.started && !s.busy && cond(s) ? calm + 1 : 0;
      if (calm >= 2) return s;
      // 画面は入力が無いと描き直さないので、ポインタを動かして次のフレームを回す（タッチの印は付けない）
      await page.mouse.move(1, 1 + (calm % 2));
      await page.waitForTimeout(250);
    }
    errors.push(`${tag}${what}: ${timeout / 1000} 秒で片付かない（${JSON.stringify(s)}）`);
    return s;
  }
  const t0 = Date.now();
  await page.goto(url);
  try {
    await page.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 });
  } catch {
    errors.push(`${tag}起動しない: ${await page.locator("#msg").textContent().catch(() => "")}`);
    await context.close();
    continue;
  }
  const started = Date.now() - t0;
  const s0 = await settle("見本の系の解析", s => s.system && (s.analyses ?? []).some(a => a.ok || a.error));
  const ready = Date.now() - t0;
  const env = await page.evaluate(() => ({
    worker: globalThis.lensbenchWorker,
    isolated: crossOriginIsolated,
    w: innerWidth,
    h: innerHeight,
    dpr: devicePixelRatio,
    heap: performance.memory ? Math.round(performance.memory.usedJSHeapSize / 1e6) : null,
  }));
  const row = { name, ...env, started, ready, narrow: s0.narrow, panes: s0.panes };
  // 幅 1100 より狭ければ 1 区画ずつ（タブレットの縦も）
  const phone = env.w < 1100;
  // パネルの中身が画面からはみ出さない（レイアウト図の場所で見る。図は後でレイアウトのパネルにしてから）
  if (s0.narrow !== phone) errors.push(`${tag}幅 ${env.w} で 1 区画ずつ=${s0.narrow}（${phone} のはず）`);
  if (phone) {
    // 下のタブをタップすると、その区画に替わる（構造は左から重なるので、ほかの区画で見る）
    const tabs = s0.tabs ?? [];
    const other = tabs.find(t => t[0] !== s0.area && t[0] !== "Structure");
    if (!other) errors.push(`${tag}下のタブが無い（${JSON.stringify(s0)}）`);
    else {
      const [x0, y0, x1, y1] = other[1];
      await page.touchscreen.tap((x0 + x1) / 2, (y0 + y1) / 2);
      const s1 = await settle("タップで区画が替わる", s => s.area === other[0], 30000);
      row.tap = s1.area === other[0];
    }
    // レイアウトの区画へ
    const lay = ((await state()).tabs ?? []).find(t => t[0] === "Figure");
    if (lay) {
      const [x0, y0, x1, y1] = lay[1];
      await page.touchscreen.tap((x0 + x1) / 2, (y0 + y1) / 2);
      const s2 = await settle("レイアウトの区画", s => s.area === lay[0], 30000);
      // 2 本指で広げる（CDP のタッチ。Chromium だけ）
      if (engine === chromium) {
        const cdp = await context.newCDPSession(page);
        // 図の真ん中で広げる（図の場所は試験用の口から）
        const [fx0, fy0, fx1, fy1] = s2.layout_rect ?? [0, 0, env.w, env.h];
        const cx = (fx0 + fx1) / 2, cy = (fy0 + fy1) / 2;
        // 1 本指で何も無い所（図の左の端、光軸の少し上。要素は真ん中にある）をドラッグすると図が動く
        const y = cy - 24, x = fx0 + 8;
        await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y, id: 1 }] });
        for (let k = 1; k <= 10; k++) {
          await cdp.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: x + 8 * k, y, id: 1 }] });
          await page.waitForTimeout(30);
        }
        await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
        const s3 = await settle("1 本指で図を動かす", s => Math.abs(s.layout_pan[0] - s2.layout_pan[0]) > 20, 30000);
        row.pan = Math.round(s3.layout_pan[0] - s2.layout_pan[0]);
        const touch = (type, d) => cdp.send("Input.dispatchTouchEvent", {
          type,
          touchPoints: type === "touchEnd" ? [] : [{ x: cx - d, y: cy, id: 1 }, { x: cx + d, y: cy, id: 2 }],
        });
        await touch("touchStart", 30);
        for (let d = 35; d <= 90; d += 5) {
          await touch("touchMove", d);
          await page.waitForTimeout(30);
        }
        await touch("touchEnd", 0);
        const s4 = await settle("ピンチで拡大", s => s.layout_zoom > s3.layout_zoom + 0.3, 30000);
        row.pinch = +(s4.layout_zoom - s3.layout_zoom).toFixed(2);
      }
    } else errors.push(`${tag}レイアウトのタブが無い（${JSON.stringify((await state()).tabs)}）`);
  }
  await page.screenshot({ path: path.join(out, `${name.replace(/[^\w]+/g, "_")}.png`) });
  report.push(row);
  await context.close();
}
await browser.close();
server.close();
console.table(report);
fs.writeFileSync(path.join(out, "report.json"), JSON.stringify(report, null, 2));
if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
console.log("ok");
