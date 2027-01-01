// lensbench の計算を回す Web Worker。中は計算用の wasm（worker/。画面の wasm とは別）で、受け渡しはバイト列
// （lensbench-gui-run の wire.rs）。最初のメッセージ（数）で何を受けるかを決める。
// URL に ?mt があれば、スレッドありの版（mt/）を読み、serve と同じ要求を受ける Worker（0）は
// rayon のスレッドを作る（ページが cross-origin isolated のときだけ index.html が付ける）。
// mt/ を読めないか、スレッドを作れなければ 1 スレッドの版に戻す
let mt = new URL(self.location.href).searchParams.has("mt");
let lb = null;
let failed = null;

// 取得が途中で切れることがあるので（2 つの Worker が同じ wasm を同時に取るときなど）、失敗したら 1 回だけやり直す
async function twice(f) {
  try {
    return await f();
  } catch (e) {
    console.warn("もう 1 回やり直す", e);
    return await f();
  }
}

// 計算の wasm を gzip で置く版（Cloudflare Pages は 1 ファイル 25 MiB まで）は、組むときにこの印を true に書き換える
// （画面の wasm の index.html と同じ）。そのときは lensbench_web_bg.wasm.gz をほどいて読む
const WASM_GZ = false;

async function unzipped(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
  return new Response(r.body.pipeThrough(new DecompressionStream("gzip")), { headers: { "Content-Type": "application/wasm" } });
}

// dir は worker.js から見たフォルダ
async function start(dir) {
  lb = await import(`${dir}/lensbench_web.js`);
  const gz = new URL(`${dir}/lensbench_web_bg.wasm.gz`, import.meta.url);
  await lb.default(WASM_GZ ? { module_or_path: unzipped(gz) } : undefined);
}

async function load() {
  if (mt) {
    try {
      await twice(() => start("./mt"));
      return;
    } catch (e) {
      console.warn("スレッドありの版を読めないので 1 スレッドで回す", e);
      mt = false;
    }
  }
  await twice(() => start("./worker"));
}

// メッセージは来た順に 1 つずつ（スレッドを作り終えてから次へ）
let queue = load().catch(e => { failed = String(e); });

// 見張りのスレッド（monitor.js、同じ wasm・同じメモリ）を作り、画面にその口（MessagePort）を渡す。
// このスレッドが計算で塞がっている間も、画面は見張りを通して中断・停止・進み具合を頼める。見張りが動き始めるまで待つ:
// 始まる前にこのスレッドが計算で塞がると、見張りは計算が終わるまで始まらない（計算のスレッドが止まっても知らせられない）
let monitor = null;
async function startMonitor() {
  try {
    const [module, memory] = lb.worker_shared();
    monitor = new Worker(new URL("monitor.js", import.meta.url), { type: "module" });
    const ch = new MessageChannel();
    const ready = new Promise((ok, fail) => {
      monitor.onmessage = ({ data }) => (data.ready ? ok() : fail(data.error));
      // 止めないと誤りが画面まで伝わり、見張りなしで続けられるのに計算が止まったことになる
      monitor.onerror = (e) => { e.preventDefault(); fail(e.message); };
    });
    monitor.postMessage({ module, memory, port: ch.port1 }, [ch.port1]);
    await ready;
    // この後の見張りの誤りは、そのまま画面へ
    monitor.onerror = null;
    self.postMessage({ monitor: ch.port2 }, [ch.port2]);
  } catch (e) {
    console.warn("見張りのスレッドを作れない（中断・進み具合は使えない）", e);
  }
}

async function handle(data) {
  try {
    if (failed) throw new Error("wasm を読み込めない: " + failed);
    if (typeof data === "number") {
      await twice(() => lb.worker_init(data));
      // 上の位（0x80）は誤りの文の言語。受ける要求は下の位（0: serve と同じ）
      if (mt && (data & 0x7f) === 0) {
        try {
          await lb.initThreadPool(Math.max(1, Math.min(navigator.hardwareConcurrency || 4, 16)));
          lb.threads_ready();
          await startMonitor();
        } catch (e) {
          console.warn("スレッドを作れないので 1 スレッドの版に戻す", e);
          mt = false;
          await load();
          await lb.worker_init(data);
        }
      }
      return;
    }
    const out = lb.worker_call(data);
    self.postMessage(out, [out.buffer]);
  } catch (err) {
    self.postMessage({ error: String((err && err.stack) || err) });
  }
}

self.onmessage = (e) => {
  queue = queue.then(() => handle(e.data));
};
