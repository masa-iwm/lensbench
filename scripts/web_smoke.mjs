// Web 版の起動確認: 配る形のフォルダ（scripts/build_web.sh の出力）を配って Chromium で開き、
// 起動できること・JavaScript のエラーと Rust の panic が出ないこと、見本の系と落としたプロジェクトの解析が
// 誤りなく結果を出すこと（wasm の試験用の口 test_state で要求が片付くのを待つ）、解析のパネルを別の窓に出すと
// その窓が自分で計算し、ブラウザ（IndexedDB）に何も書かないことを確かめ、画面を撮る。
//
//   node scripts/web_smoke.mjs target/web shot.png
//
// 要るもの: npm の playwright（Chromium）
//
// LENSES=<数> を渡すと、カタログの別の窓の一覧の品がその数か確かめる（同梱のカタログを足した入口の Web 版を回すとき）
//
// STORE=/store/ のように端末をまたいで合わせる置き場の URL を渡すと、その下に約束（lensbench-gui-run の web_remote.rs）どおりの
// 置き場をメモリに立てる（置き場を組み込んだ入口の Web 版を回すとき。無いと一覧の GET が 404 で誤りになる）
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { chromium } from "playwright";

const [dir = "target/web", shot = "web-smoke.png"] = process.argv.slice(2);
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm",
  ".png": "image/png", ".ttf": "font/ttf" };
const storeAt = process.env.STORE;
const store = new Map(); // パス → [版, 中身]
let storeVer = 0;
function serveStore(req, res, rel) {
  const m = req.method;
  if (rel === "") {
    const list = [...store].map(([p, [etag, b]]) => ({ path: p, etag, size: b.length }));
    return res.writeHead(m === "GET" ? 200 : 405, { "Content-Type": "application/json" }).end(JSON.stringify(list));
  }
  const cur = store.get(rel);
  const im = req.headers["if-match"];
  if (m === "GET") return cur ? res.writeHead(200, { ETag: cur[0] }).end(cur[1]) : res.writeHead(404).end();
  if (m === "DELETE") {
    if (!cur || im !== cur[0]) return res.writeHead(412).end();
    store.delete(rel);
    return res.writeHead(204).end();
  }
  if (m !== "PUT") return res.writeHead(405).end();
  const ok = req.headers["if-none-match"] === "*" ? !cur : !!cur && im === cur[0];
  const chunks = [];
  req.on("data", c => chunks.push(c));
  req.on("end", () => {
    if (!ok) return res.writeHead(412).end();
    const etag = `"${++storeVer}"`;
    store.set(rel, [etag, Buffer.concat(chunks)]);
    res.writeHead(200, { ETag: etag, "Content-Type": "application/json" }).end(JSON.stringify({ etag }));
  });
}
// 途中で切るために止めている計算の wasm の取得（null なら切らない）。2 つそろってから切るので、2 つの計算の Worker の
// どちらが先に頼んでも、それぞれの 1 回目になる（下の「計算の wasm の取得が切れても」）
let held = null;
const server = http.createServer((req, res) => {
  const pathname = decodeURIComponent(new URL(req.url, "http://x").pathname);
  if (storeAt && pathname.startsWith(storeAt)) return serveStore(req, res, pathname.slice(storeAt.length));
  const p = path.join(dir, pathname);
  const f = fs.existsSync(p) && fs.statSync(p).isDirectory() ? path.join(p, "index.html") : p;
  if (!fs.existsSync(f)) {
    res.writeHead(404).end();
    return;
  }
  // _headers と同じ（スレッドに要る）。HEADERS=0 は GitHub Pages と同じく付けない（coi.js が付け直す）
  const h = { "Content-Type": types[path.extname(f)] ?? "application/octet-stream" };
  if (process.env.HEADERS !== "0") {
    h["Cross-Origin-Opener-Policy"] = "same-origin";
    h["Cross-Origin-Embedder-Policy"] = "require-corp";
  }
  if (held && /\/(worker|mt)\/.*\.wasm(\.gz)?$/.test(pathname)) {
    held.push(() => {
      const b = fs.readFileSync(f);
      res.writeHead(200, { ...h, "Content-Length": b.length });
      res.write(b.subarray(0, b.length >> 1), () => res.destroy());
    });
    if (held.length === 2) {
      const both = held;
      held = null;
      for (const send of both) send();
    }
    return;
  }
  res.writeHead(200, h);
  fs.createReadStream(f).pipe(res);
});
await new Promise(r => server.listen(0, "127.0.0.1", r));
// ST=1 は 1 スレッドの版（?st）
const url = `http://127.0.0.1:${server.address().port}/${process.env.ST ? "?st" : ""}`;

const browser = await chromium.launch({
  args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--disable-popup-blocking"],
});
const context = await browser.newContext({ viewport: { width: 1400, height: 860 }, locale: "ja-JP" });
// ページごとに IndexedDB へ書いた回数を数える（別の窓は書かないはず）
await context.addInitScript(() => {
  window.__idbWrites = 0;
  for (const m of ["put", "add", "delete", "clear"]) {
    const f = IDBObjectStore.prototype[m];
    IDBObjectStore.prototype[m] = function (...a) {
      window.__idbWrites++;
      return f.apply(this, a);
    };
  }
});
const page = await context.newPage();
const errors = [];
const watch = (p, tag) => {
  p.on("pageerror", e => errors.push(`${tag}pageerror: ${e}`));
  p.on("console", m => {
    if (m.type() === "error" || /panicked/.test(m.text())) errors.push(`${tag}console: ${m.text()}`);
  });
};
watch(page, "");
const t0 = Date.now();
await page.goto(url);
try {
  // 起動すると index.html の「読み込み中」の表示が消える
  await page.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 });
} catch {
  errors.push(`起動しない: ${await page.locator("#msg").textContent().catch(() => "")}`);
}
console.log(`起動 ${Date.now() - t0} ms`);
const iso = await page.evaluate(() => [crossOriginIsolated, globalThis.lensbenchWorker]);
console.log(`cross-origin isolated ${iso[0]}、計算の Worker ${iso[1]}`);
if (process.env.EXPECT_MT === "1" && iso[1] !== "worker.js?mt") errors.push("スレッドありの版になっていない");
// 画面のスレッドが止まった長さ（計算は Web Worker で回るので、解析中も短いはず）
await page.evaluate(() => {
  window.__gap = 0;
  let last = performance.now();
  const f = t => { window.__gap = Math.max(window.__gap, t - last); last = t; requestAnimationFrame(f); };
  requestAnimationFrame(f);
});
// 画面の今の様子（wasm の試験用の口 test_state、GAR-25）。画面は canvas なので DOM からは見えない。
// index.html が読んだのと同じモジュール（ES モジュールは 1 回だけ読まれる）
const state = (p = page) => p.evaluate(async () => JSON.parse((await import("./lensbench_web.js")).test_state()));
// 操作（画面の操作の JSON）を入れる。形が合わず読めなければ誤りに足す（黙って進むと、待ちの時間切れだけが出て元が分からない）
async function sendOp(p, who, o) {
  const ok = await p.evaluate(async j => (await import("./lensbench_web.js")).test_send(j), JSON.stringify(o));
  if (!ok) errors.push(`${who}: 操作を入れられない（${JSON.stringify(o)}）`);
}
// 要求が片付き、cond を満たすまで待つ（固定の時間で待たない）。待ちきれなければ最後の様子を返して誤りに足す
async function settle(what, cond, timeout = 120000, p = page) {
  const t = Date.now();
  let s;
  // 片付いた様子が 2 回続けて見えたら（次の要求を出す前の 1 フレームを拾わないように）
  let calm = 0;
  while (Date.now() - t < timeout) {
    s = await state(p).catch(() => ({}));
    calm = s.started && !s.busy && cond(s) ? calm + 1 : 0;
    if (calm >= 2) {
      console.log(`${what}: ${Date.now() - t} ms`);
      return s;
    }
    await p.waitForTimeout(250);
  }
  errors.push(`${what}: ${timeout / 1000} 秒で片付かない（${JSON.stringify(s)}）`);
  return s;
}
// 解析パネルの結果: 1 つ以上あり、誤りのものが無い
const analysesOk = (what, s) => {
  const bad = (s.analyses ?? []).filter(a => a.error);
  for (const a of bad) errors.push(`${what}: 解析 ${a.cmd} が誤り: ${a.error}`);
  if (!(s.analyses ?? []).some(a => a.ok)) errors.push(`${what}: 結果の出た解析パネルが無い（${JSON.stringify(s)}）`);
  if (s.status_error) errors.push(`${what}: 下の行が誤り: ${s.status}`);
};
// 起動時に開く見本の系を読み、解析が回り終わるのを待つ
const s0 = await settle("見本の系の解析", s => s.system && (s.analyses ?? []).some(a => a.ok || a.error));
analysesOk("見本の系", s0);
// 開く: 例題のプロジェクトを canvas に落とす（窓にファイルを落とすのと同じ道。ファイル選択の窓は CI で出ないことがある）
const drop = async file => {
  const n = path.basename(file);
  await page.evaluate(([n, text]) => {
    const dt = new DataTransfer();
    dt.items.add(new File([text], n, { type: "application/json" }));
    const c = document.querySelector("canvas");
    for (const type of ["dragenter", "dragover", "drop"]) {
      c.dispatchEvent(new DragEvent(type, { dataTransfer: dt, bubbles: true, cancelable: true }));
    }
  }, [n, fs.readFileSync(file, "utf8")]);
  return n;
};
const file = path.resolve("examples/projects/P8_catalog_two.json");
// 落としてから系が組めるまで、画面が待ちの表示を出したか（毎フレーム見て集める）
await page.evaluate(async () => {
  const m = await import("./lensbench_web.js");
  window.__opening = new Set();
  const f = () => {
    const t = JSON.parse(m.test_state()).opening;
    if (t) window.__opening.add(t);
    if (!window.__openingEnd) requestAnimationFrame(f);
  };
  requestAnimationFrame(f);
});
const name = await drop(file);
// 開いたファイルの名前が題に出て、その系の解析が回り終わるまで待つ
await page.waitForFunction(n => document.title.includes(n), name, { timeout: 60000 })
  .catch(async () => errors.push(`落としたのに題が「${name}」にならない（題: ${await page.title()}）`));
// 開いたファイルは今の文書が空でなければ新しいタブ（別の文書）に入り、系の世代 sys_gen は文書ごとに 1 から数えるので、
// 前の文書の世代とは比べず、開いたファイルの文書で系があり解析が回り終わったのを待つ
const s1 = await settle("開いたプロジェクトの解析", s => s.system && (s.file === name || s.doc === name) && (s.analyses ?? []).some(a => a.ok || a.error));
analysesOk("開いたプロジェクト", s1);
const opening = await page.evaluate(() => { window.__openingEnd = true; return [...window.__opening]; });
console.log(`開いている間の表示: ${opening.join(" / ")}`);
if (!opening.length) errors.push("開いたプロジェクト: 読み込み中の表示が出ない");
if (s1.opening) errors.push(`開いたプロジェクト: 読み込みが終わっても待ちの表示のまま（${s1.opening}）`);
const gap = await page.evaluate(() => window.__gap);
// 別の窓: 解析のパネルを別の窓に出すと、その窓が自分の計算の Worker で解析を回し、ブラウザに何も残さない
if (!process.env.NO_POPUP) {
  const popupP = context.waitForEvent("page", { timeout: 60000 });
  const moved = await page.evaluate(async () => (await import("./lensbench_web.js")).test_detach_analysis());
  // 画面は入力が無いと描き直さないので、マウスを動かして次のフレームを回す
  for (let i = 0; i < 5; i++) await page.mouse.move(300 + 10 * i, 300);
  if (!moved) errors.push("別の窓: 出せる解析のパネルが無い");
  else {
    const popup = await popupP.catch(() => null);
    if (!popup) errors.push(`別の窓が開かない（${JSON.stringify(await state())}）`);
    else {
      watch(popup, "別の窓: ");
      await popup.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 }).catch(() => {});
      const s2 = await settle("別の窓の解析", s => s.calc_window && s.system && (s.analyses ?? []).some(a => a.ok || a.error),
        120000, popup);
      analysesOk("別の窓", s2);
      // 元のタブが変わったものを書き終えるまで少し待ってから数える
      await popup.waitForTimeout(3000);
      const w = await popup.evaluate(() => window.__idbWrites);
      const wm = await page.evaluate(() => window.__idbWrites);
      console.log(`IndexedDB へ書いた回数: 元のタブ ${wm}、別の窓 ${w}`);
      if (w !== 0) errors.push(`別の窓が IndexedDB に ${w} 回書いた（残すのは元のタブだけ）`);
      if (wm === 0) errors.push("元のタブが IndexedDB に書いていない（数え方が効いていない）");
    }
  }
}
// 文書のパネル（レンズデータ）を別の窓に出すと、その窓は元のタブの組合せと系の写しを持って自分で描き、窓での操作は
// 元のタブが当てて（元に戻す段も元のタブに積む）写しで窓に戻る
if (!process.env.NO_POPUP) {
  const before = await settle("別の窓を出す前", s => s.system);
  const popupP = context.waitForEvent("page", { timeout: 60000 });
  const moved = await page.evaluate(async () => (await import("./lensbench_web.js")).test_detach_panel('"LensData"'));
  for (let i = 0; i < 5; i++) await page.mouse.move(300 + 10 * i, 320);
  const popup = moved ? await popupP.catch(() => null) : null;
  if (!popup) errors.push(`文書のパネルの別の窓が開かない（${JSON.stringify(await state())}）`);
  else {
    watch(popup, "文書の窓: ");
    await popup.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 }).catch(() => {});
    const p0 = await settle("文書の窓が写しを受ける",
      s => s.calc_window && s.copy_ready && s.system && s.combo.picks === before.combo.picks, 120000, popup);
    const gap2 = Math.round((p0.combo.stop_gap + 1.25) * 100) / 100;
    // 前の絞りの後の空気を変える文書の操作（serve の doc_edit と同じ形）
    await sendOp(popup, "文書の窓", { op: "edit", edit: { ops: [{ op: "set_air", fields: { t: gap2 } }] } });
    for (let i = 0; i < 3; i++) await popup.mouse.move(200 + 10 * i, 200);
    const m1 = await settle("元のタブが窓の操作を当てる", s => s.combo.stop_gap === gap2);
    if (!(m1.hist > before.hist)) errors.push(`元のタブに元に戻す段が積まれない（${before.hist} → ${m1.hist}）`);
    await settle("窓に当てた結果が写しで戻る", s => s.combo.stop_gap === gap2, 60000, popup);
  }
}
// レイアウトの別の窓で選んだ要素は元のタブでも選ばれる。カタログの別の窓は一覧を自分で読む
if (!process.env.NO_POPUP) {
  for (const kind of ["Layout", "Catalog"]) {
    const popupP = context.waitForEvent("page", { timeout: 60000 });
    const moved = await page.evaluate(async k => (await import("./lensbench_web.js")).test_detach_panel(k), `"${kind}"`);
    for (let i = 0; i < 5; i++) await page.mouse.move(300 + 10 * i, 340);
    const popup = moved ? await popupP.catch(() => null) : null;
    if (!popup) {
      errors.push(`${kind} の別の窓が開かない（${JSON.stringify(await state())}）`);
      continue;
    }
    watch(popup, `${kind} の窓: `);
    await popup.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 }).catch(() => {});
    const p0 = await settle(`${kind} の窓が写しを受ける`, s => s.calc_window && s.copy_ready && s.system, 120000, popup);
    if (kind === "Layout") {
      const k = p0.sel === 1 ? 0 : 1;
      // 見え方の写しの欄は全部書く（1 つでも欠けると読めない。型は lensbench-gui の copy_panel.rs の ViewCopy）
      const pick = { element: ["PCX-100", "ACH-45"][k] };
      await sendOp(popup, "レイアウトの窓", { op: "view", view: { pick, cur: null, auto: true, glass_to: null, report: null, report_order: "" } });
      for (let i = 0; i < 3; i++) await popup.mouse.move(200 + 10 * i, 220);
      await settle("レイアウトの窓で選んだ要素が元のタブで選ばれる", s => s.sel === k);
    } else {
      const c = await settle("カタログの窓が一覧を読む", s => s.lenses > 0, 120000, popup);
      // LENSES=<数> は一覧に並ぶはずの品の数（同梱のカタログを足した入口の Web 版で、足した品が並ぶか）
      const want = process.env.LENSES;
      if (want && c.lenses !== Number(want)) errors.push(`カタログの一覧の品が ${c.lenses}（${want} のはず）`);
      else console.log(`カタログの一覧の品: ${c.lenses}`);
      // 前もって作った一覧のある版は、計算の Worker を待たずに画面が一覧を取る（worker は Worker が一覧を作る時間）
      if (want && c.lenses_ms.load?.worker !== 0) errors.push(`一覧を画面が取っていない（${JSON.stringify(c.lenses_ms)}）`);
    }
  }
}
// 長い計算のパネル（ズーム）の別の窓: 設定は窓と元のタブで写し合い、「解く」は元のタブが回して走り・結果が窓に戻る。
// ズームは状態を名前で解くので、状態を持つ見本（3 群のズーム）を開いてから。窓には変数の表を出す（結果のカードは回してから）
if (!process.env.NO_POPUP) {
  const zname = await drop(path.resolve("examples/projects/P17_zoom_three_groups.json"));
  await settle("状態を持つ見本の解析", s => s.system && (s.file === zname || s.doc === zname) && (s.analyses ?? []).some(a => a.ok || a.error));
  const popupP = context.waitForEvent("page", { timeout: 60000 });
  const moved = await page.evaluate(async () => (await import("./lensbench_web.js")).test_detach_panel('{"RunTable":"variables"}'));
  for (let i = 0; i < 5; i++) await page.mouse.move(300 + 10 * i, 360);
  const popup = moved ? await popupP.catch(() => null) : null;
  if (!popup) errors.push(`ズームの別の窓が開かない（${JSON.stringify(await state())}）`);
  else {
    watch(popup, "ズームの窓: ");
    await popup.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 }).catch(() => {});
    const z0 = await settle("ズームの窓が設定を受ける", s => s.calc_window && s.zoom.ready && s.system, 120000, popup);
    const steps = z0.zoom.steps + 3;
    const send = async o => {
      await sendOp(popup, "ズームの窓", o);
      for (let i = 0; i < 3; i++) await popup.mouse.move(200 + 10 * i, 240);
    };
    // 窓で設定を変えたことにする（窓は揃っている設定と違えば元のタブへ送る）
    // （欄の無い設定は既定のまま読む）
    await send({ op: "tool", set: { zoom: { steps, states: { wide: { on: true }, tele: { on: true } }, vars: [{ name: "G2.shift" }] } } });
    await settle("窓の設定が元のタブに写る", s => s.zoom.steps === steps);
    // 解く（元のタブが回し、結果か誤りが窓に戻る）
    await send({ op: "run", act: { start: "zoom" } });
    await settle("元のタブがズームを回し終える", s => s.zoom.run && !s.zoom.run.running, 120000);
    const zw = await settle("ズームの結果が窓に写る", s => s.zoom.run && !s.zoom.run.running, 60000, popup);
    console.log(`ズーム（窓）: 結果 ${zw.zoom.run?.result}、誤り ${zw.zoom.run?.error}`);
    // 誤りで終わっても緑にしない（前は送る形の誤りで毎回誤りになっていたのに気づけなかった）
    if (!zw.zoom.run?.result || zw.zoom.run?.error) errors.push(`ズーム（窓）が結果を返さない（誤り: ${zw.zoom.run?.error}）`);
  }
}
// 最適化の結果のカードの別の窓も同じ（設定を写し合い、「始める」は元のタブが回して結果が窓に戻る）。カードは元のタブで 1 回
// 回すと出る
if (!process.env.NO_POPUP) {
  for (const o of [
    { op: "tool", set: { optimize: { set: { iters: "2" }, vars: [{ name: "3.t" }] } } },
    { op: "run", act: { start: "optimize" } },
  ]) await sendOp(page, "最初の最適化", o);
  await settle("元のタブの最初の最適化", s => s.opt.run && !s.opt.run.running, 180000);
  const popupP = context.waitForEvent("page", { timeout: 60000 });
  const moved = await page.evaluate(async () => (await import("./lensbench_web.js")).test_detach_panel('{"Run":"optimize"}'));
  for (let i = 0; i < 5; i++) await page.mouse.move(300 + 10 * i, 380);
  const popup = moved ? await popupP.catch(() => null) : null;
  if (!popup) errors.push(`最適化の別の窓が開かない（${JSON.stringify(await state())}）`);
  else {
    watch(popup, "最適化の窓: ");
    await popup.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 }).catch(() => {});
    const o0 = await settle("最適化の窓が設定を受ける", s => s.calc_window && s.zoom.ready && s.system && s.opt.run, 120000, popup);
    const iters = Number(o0.opt.iters) + 2;
    const send = async o => {
      await sendOp(popup, "最適化の窓", o);
      for (let i = 0; i < 3; i++) await popup.mouse.move(200 + 10 * i, 260);
    };
    // パネルの設定の欄は `set`（欄の名前 → 打った文字。空の欄は既定）で写る
    await send({ op: "tool", set: { optimize: { set: { iters: String(iters) }, vars: [{ name: "3.t" }] } } });
    await settle("最適化の窓の設定が元のタブに写る", s => Number(s.opt.iters) === iters);
    await send({ op: "run", act: { start: "optimize" } });
    const again = s => s.opt.run && !s.opt.run.running && s.opt.run.id > o0.opt.run.id;
    await settle("元のタブが最適化を回し終える", again, 180000);
    const ow = await settle("最適化の結果が窓に写る", again, 60000, popup);
    console.log(`最適化（窓）: 結果 ${ow.opt.run?.result}、誤り ${ow.opt.run?.error}`);
  }
}
// 実行の解析の停止と進み（スレッドありの版だけ）。計算の Web Worker は要求を 1 つずつ回すので、実行はボードのカードの
// 解析の後ろで待つことがある。待っている間は、カードの進みを実行の進みとして出さず、止めると実行だけを始めずに終わらせる
if (iso[1] === "worker.js?mt") {
  const send = o => sendOp(page, "非順次の実行", o);
  // 画面は入力が無いと描き直さないので、マウスを動かしながら cond を待つ（計算の途中の様子を見るので settle は使わない）
  const until = async (what, cond, timeout = 120000) => {
    const t = Date.now();
    let s;
    for (let i = 0; Date.now() - t < timeout; i++) {
      await page.mouse.move(300 + (i % 10), 400);
      s = await state();
      if (cond(s)) return s;
      await page.waitForTimeout(50);
    }
    errors.push(`${what}: ${timeout / 1000} 秒で来ない（${JSON.stringify(s.nsc)}）`);
    return s;
  };
  const grid = g => send({ op: "tool", set: { nsc: { cmd: "nsc", args: { grid: String(g) } } } });
  await settle("非順次の実行の前", s => s.system);
  await grid(1001);
  await send({ op: "run", act: { start: "nsc" } });
  await until("非順次の実行の進み", s => s.nsc.progress?.[0] > 0);
  await send({ op: "run", act: { stop: "nsc" } });
  const a = await until("非順次の実行が止まる", s => s.nsc.state !== "running");
  if (a.nsc.state !== "stopped") errors.push(`非順次の実行が止まらずに終わった（${JSON.stringify(a.nsc)}）`);
  // 重い設定のカードを足し、それが回っている間に軽い実行を頼む
  const cards = new Set(a.analyses.map(x => x.panel));
  await send({ op: "run", act: { board: a.nsc.id } });
  const card = s => s.analyses.find(x => !cards.has(x.panel));
  await until("カードの解析が回る", s => card(s)?.inflight);
  await grid(5);
  await send({ op: "run", act: { start: "nsc" } });
  await until("実行がカードの後ろで待つ", s => s.nsc.state === "running" && card(s)?.inflight);
  // 約 1 秒見る。回数で決めると、描くのが遅い機械（別の窓をいくつも開いた後の 1 フレームが約 1 秒）で、見ているうちに
  // カードが終わる
  const seen = Date.now();
  for (let i = 0; Date.now() - seen < 1000; i++) {
    await page.mouse.move(320 + (i % 20), 400);
    const s = await state();
    if (card(s)?.inflight && s.nsc.progress) errors.push(`カードの進みが実行の進みに出た（${JSON.stringify(s.nsc)}）`);
    await page.waitForTimeout(50);
  }
  await send({ op: "run", act: { stop: "nsc" } });
  const w = await until("待っている実行が止まる", s => s.nsc.state !== "running", 5000);
  if (w.nsc.state !== "stopped" || !card(w)?.inflight) errors.push(`待っている実行だけが止まらない（${JSON.stringify([w.nsc, card(w)])}）`);
  const b = await settle("カードと実行が終わる", s => s.nsc.state !== "running" && !card(s)?.inflight, 300000);
  if (!card(b)?.ok) errors.push(`実行を止める操作でカードの解析が止まった（${JSON.stringify(card(b))}）`);
  if (b.nsc.state !== "stopped") errors.push(`止めた実行が回った（${JSON.stringify(b.nsc)}）`);
}
// 計算の wasm の取得が切れても、やり直してカタログの一覧が出る（計算の Worker は 2 つ。それぞれの 1 回目を切る）。
// 切った取得はコンソールに誤りで出るので、このページのコンソールは見ない
{
  held = [];
  const c = await browser.newContext({ viewport: { width: 1400, height: 860 }, locale: "ja-JP" });
  // Chromium は同じ URL の取得を、先の 1 つの返事が来るまで（最長 20 秒）キャッシュの順番待ちで止める。route を置くと
  // キャッシュを使わなくなり、2 つの取得が並んで来る
  // 前もって作った一覧のある版は、画面の取得も 1 回目を切る（Worker が代わりに答える）
  let list = 0;
  await c.route("**/*", r => /\/lenses\.json\.gz$/.test(r.request().url()) && r.request().frame() && !list++ ? r.abort() : r.continue());
  const p = await c.newPage();
  await p.goto(url);
  await p.waitForFunction(() => !document.getElementById("msg"), null, { timeout: 120000 }).catch(() => {});
  const jog = setInterval(() => p.mouse.move(300 + Date.now() % 50, 300).catch(() => {}), 200);
  const cut = await settle("計算の wasm の取得が切れた後の一覧", s => s.lenses > 0 && s.glasses > 0 && s.system, 60000, p);
  clearInterval(jog);
  if (list && !(cut.lenses_ms.load?.worker > 0)) errors.push(`画面の一覧の取得を切った後に Worker が答えていない（${JSON.stringify(cut.lenses_ms)}）`);
  if (held) errors.push(`計算の wasm の取得を切れていない（来たのは ${held.length} 回）`);
  await c.close();
}
console.log(`画面が止まった最長 ${gap.toFixed(0)} ms`);
if (storeAt) console.log(`置き場のファイル: ${[...store.keys()].join(", ") || "なし"}`);
await page.screenshot({ path: shot });
await browser.close();
server.close();
if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
console.log("ok");
