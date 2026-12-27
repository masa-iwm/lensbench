// Web 版の外部ストレージ（Google Drive・OneDrive）のブラウザ側。web_cloud.rs から呼ぶ。
//
// ページは cross-origin isolated（COOP same-origin・COEP require-corp、スレッドの版に要る）なので、ログインの窓と
// ファイルの窓（Google Picker・OneDrive の File Picker）はこのページの中では出せない。同じオリジンの別の窓
// （cloud.html、COOP・COEP を付けない）を開いてそこでログインとファイルの窓を出し、選んだファイルとトークンを
// BroadcastChannel で受け取る。読み書きはこのページから各サービスの API を CORS で直に呼ぶ（COEP は CORS の
// 読み込みを止めない）。トークンはこのページのメモリだけに置く。
//
// 試験では globalThis.lbCloudFake に同じ形の偽物（login・pick・meta・get・update・create）を置くと、それを使う

const tokens = {}; // provider → { token, until }
// 待っているログインの窓の断り（次の窓を開くと前の待ちは "superseded" で終わる。窓を閉じたまま答えが来ない場合など）
let waiting = null;
const fake = () => globalThis.lbCloudFake;
const GD = "https://www.googleapis.com";
const MS = "https://graph.microsoft.com/v1.0";

function err(code, message) {
  const e = new Error(message || code);
  e.code = code;
  return e;
}

// ログインの窓を開き、トークンと選んだファイル（op が "pick" のとき）を待つ。答えは JSON の文字
export async function cloud_helper(p, op, cfg) {
  if (fake()) {
    const files = op === "pick" ? await fake().pick(p) : (await fake().login(p), []);
    tokens[p] = { token: "fake", until: Infinity };
    return JSON.stringify(files);
  }
  if (waiting) waiting(err("superseded"));
  const ch = crypto.randomUUID();
  const bc = new BroadcastChannel("lensbench-cloud-" + ch);
  // アカウントを選ぶ画面は、このページで最初のログインのときだけ（ファイルを選ぶたびには出さない）
  const select = tokens[p] ? "" : "1";
  // まだ有効なトークンがあれば、ファイルの窓はログインをとばす（窓から求められたら渡す）。OneDrive は窓のトークンも要る
  const live = (t) => !!t && Date.now() < t.until;
  const have = tokens[p];
  const reuse = op === "pick" && live(have) && (p !== "onedrive" || live(have.picker)) ? "1" : "";
  const left = (t) => Math.floor((t.until - Date.now()) / 1000) + 120;
  // left の逆。下限を付けると、窓を開くたびに期限が延びて、切れたトークンを使い続ける
  const until = (sec) => Date.now() + ((sec || 3600) - 120) * 1000;
  const keep = (m) => {
    tokens[p] = { token: m.token, until: until(m.expires) };
    if (m.picker && m.picker.token) tokens[p].picker = { base: m.picker.base, token: m.picker.token, until: until(m.picker.expires) };
  };
  const q = new URLSearchParams({ op, p, ch, cfg, select, reuse });
  const w = window.open("cloud.html?" + q, "lensbench-cloud", "popup,width=760,height=680");
  if (!w) {
    bc.close();
    throw err("popup");
  }
  let m, mine;
  try {
    m = await new Promise((ok, ng) => {
      const t = setTimeout(() => ng(err("timeout")), 15 * 60 * 1000);
      waiting = mine = (e) => {
        clearTimeout(t);
        ng(e);
      };
      bc.onmessage = (e) => {
        if (e.data && e.data.need === "grant") {
          const g = reuse && live(have) ? { token: have.token, expires: left(have) } : null;
          if (g && have.picker) g.picker = { base: have.picker.base, token: have.picker.token, expires: left(have.picker) };
          bc.postMessage({ grant: g });
          return;
        }
        // ログインできた時点で覚える（ファイルの窓をキャンセルした・窓を閉じたときも次はログインをとばす）
        if (e.data && e.data.keep) {
          if (e.data.keep.token) keep(e.data.keep);
          return;
        }
        clearTimeout(t);
        ok(e.data);
      };
    });
  } finally {
    if (waiting === mine) waiting = null;
    bc.close();
  }
  if (!m.ok) throw err(m.code || "failed", m.error);
  keep(m);
  return JSON.stringify(m.files || []);
}

export function cloud_signed_in(p) {
  const t = tokens[p];
  return !!t && Date.now() < t.until;
}

async function api(p, method, url, body, headers = {}) {
  const t = tokens[p];
  if (!t || Date.now() >= t.until) throw err("auth");
  const r = await fetch(url, { method, body, headers: { ...headers, Authorization: "Bearer " + t.token } });
  if (r.status === 401) {
    delete tokens[p];
    throw err("auth");
  }
  if (r.status === 412) throw err("conflict");
  if (!r.ok) {
    let text = "";
    try {
      text = (await r.text()).slice(0, 300);
    } catch (_) {}
    throw err("http", `HTTP ${r.status} ${text}`);
  }
  return r;
}

const msItem = (id, drive) => (drive ? `${MS}/drives/${encodeURIComponent(drive)}/items/${encodeURIComponent(id)}` : `${MS}/me/drive/items/${encodeURIComponent(id)}`);

// ファイルの名前・版・親のフォルダ（JSON の文字 {name, version, parent, drive}）
export async function cloud_meta(p, id, drive) {
  if (fake()) return JSON.stringify(await fake().meta(p, id));
  if (p === "gdrive") {
    const r = await api(p, "GET", `${GD}/drive/v3/files/${encodeURIComponent(id)}?fields=id,name,version,parents&supportsAllDrives=true`);
    const j = await r.json();
    return JSON.stringify({ name: j.name, version: String(j.version), parent: (j.parents || [])[0] || null, drive: null });
  }
  const r = await api(p, "GET", msItem(id, drive) + "?$select=id,name,eTag,parentReference");
  const j = await r.json();
  return JSON.stringify({ name: j.name, version: j.eTag, parent: j.parentReference?.id || null, drive: j.parentReference?.driveId || drive || null });
}

// 中身
export async function cloud_get(p, id, drive) {
  if (fake()) return await fake().get(p, id);
  const url = p === "gdrive" ? `${GD}/drive/v3/files/${encodeURIComponent(id)}?alt=media&supportsAllDrives=true` : msItem(id, drive) + "/content";
  const r = await api(p, "GET", url);
  return new Uint8Array(await r.arrayBuffer());
}

// 書き直す。version は開いたときの版（OneDrive は If-Match で守る。Drive は呼ぶ側が先に版を確かめる）。
// 答えは新しい版。版が合わなければ code "conflict" で投げる
export async function cloud_update(p, id, drive, version, bytes) {
  if (fake()) return await fake().update(p, id, version, bytes);
  if (p === "gdrive") {
    const r = await api(p, "PATCH", `${GD}/upload/drive/v3/files/${encodeURIComponent(id)}?uploadType=media&fields=id,version&supportsAllDrives=true`, bytes, { "Content-Type": "application/octet-stream" });
    return String((await r.json()).version);
  }
  const r = await api(p, "PUT", msItem(id, drive) + "/content", bytes, { "If-Match": version, "Content-Type": "application/octet-stream" });
  return (await r.json()).eTag;
}

// 新しく作る（parent が無ければ一番上のフォルダ）。同じ名前があれば OneDrive は名前を変える。答えは JSON の文字
// {id, name, version, parent, drive}
export async function cloud_create(p, drive, parent, name, bytes) {
  if (fake()) return JSON.stringify(await fake().create(p, parent, name, bytes));
  if (p === "gdrive") {
    const meta = { name, ...(parent ? { parents: [parent] } : {}) };
    const b = "lensbench" + crypto.randomUUID().replaceAll("-", "");
    const body = new Blob([
      `--${b}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n${JSON.stringify(meta)}\r\n`,
      `--${b}\r\nContent-Type: application/octet-stream\r\n\r\n`,
      bytes,
      `\r\n--${b}--`,
    ]);
    const r = await api(p, "POST", `${GD}/upload/drive/v3/files?uploadType=multipart&fields=id,name,version,parents&supportsAllDrives=true`, body, { "Content-Type": `multipart/related; boundary=${b}` });
    const j = await r.json();
    return JSON.stringify({ id: j.id, name: j.name, version: String(j.version), parent: (j.parents || [])[0] || null, drive: null });
  }
  const where = parent ? `${msItem(parent, drive)}:/${encodeURIComponent(name)}:/content` : `${MS}/me/drive/root:/${encodeURIComponent(name)}:/content`;
  const r = await api(p, "PUT", where + "?@microsoft.graph.conflictBehavior=rename", bytes, { "Content-Type": "application/octet-stream" });
  const j = await r.json();
  return JSON.stringify({ id: j.id, name: j.name, version: j.eTag, parent: j.parentReference?.id || null, drive: j.parentReference?.driveId || null });
}

export function cloud_now() {
  return Date.now() / 1000;
}
