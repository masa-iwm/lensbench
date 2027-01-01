# Web 版

GUI（lensbench-gui）を wasm にしてブラウザで動かす。コードはネイティブと共通で、違うのは次の所だけ
（`cfg(target_arch = "wasm32")` で切り替える）。

| 所 | ネイティブ | Web |
|---|---|---|
| ファイル（`lensbench_core::vfs`） | `std::fs` | プロセスの中の保管場所（パス → 中身）。サンプルは起動時に入れる |
| 計算（`lensbench-gui-run` の `worker.rs`） | 別のスレッド | Web Worker（`worker.js`、中は同じ wasm）。ファイルの保管場所は要求・結果と一緒に互いに写す（`wire.rs`） |
| 並列（`lensbench_core::par`） | rayon | ページが cross-origin isolated なら、計算の Web Worker の中で rayon のスレッド（wasm-bindgen-rayon、`mt/` の版）。そうでなければ逐次 |
| SIMD | AVX（実行時に判定） | simd128（両方の版。自動ベクトル化と、Zernike のフィッティングの AᵀA は命令を明示した経路。値は同じ） |
| ファイルのウィンドウ（`files.rs`） | rfd（Linux は zenity） | 開く: ブラウザのファイル選択（複数選べる）で `/uploads/` に入れる。保存: `/downloads/` に書いてダウンロード。ウィンドウに落としても開ける |
| 時計 | `std::time::Instant` | `web_time::Instant`（ネイティブでは std そのもの） |
| アロケータ | mimalloc | デフォルト |
| 別のウィンドウ（パネルを外に出す） | OS のウィンドウ（egui の viewport） | ブラウザの別のウィンドウ（`web_tabs.rs`、下の「別のウィンドウのパネル」）。解析と文書のパネルはウィンドウが元のタブの写しを持って自分で描き、ほかは元のタブが描いた画面を送る |
| 日本語フォント | OS のフォント | Noto Sans JP（SIL OFL 1.1）を字を絞って配る（`scripts/web_font.py`） |

Web では使えないもの: serve・watch・run（TCP・別プロセス）、スクリプトの実行（PC の Python を起こす）、OpticStudio との連携。
1 スレッドの版（cross-origin isolated でないページ・`?st`）では、解析の途中の中断（システムを変えると古い結果は捨てるが、
計算は最後まで回る）と、最適化・公差・レンズの差し替えの進み具合の表示・停止も効かない（下の「中断と進み具合」）。

## モバイル（スマートフォン・タブレット）

同じアプリを小さい画面とタッチで使う。タブレットを主にし、スマートフォンは見るのと数値の変更までを確かめている。

- **図の操作（タッチ）**: 2 本指のドラッグ＝移動、ピンチ＝指の中心で拡大縮小、長押し＝右クリックのメニュー、ダブルタップ＝
  全体。1 本指のドラッグは、ほかの役の無い図（グラフ・ガラスマップ）では移動、レイアウト図では何も無い所から始めたときだけ
  移動（要素の上からは要素を動かす）、3D の図では回す。図の右下の道具（＋・－・囲んで拡大・全体）はタッチの画面では常に出す
- **ツールチップ**: 指で押さえている間に出る（離すと消える）。さらに押さえ続けるとメニュー
- **指の大きさ**: 一度触られたら（タッチの画面と分かったら）ボタン・欄・スクロールのつまみを大きくする
- **狭い画面**: 幅が 1100 pt より狭い（スマートフォン・タブレットの縦）と 1 エリアずつ出し、下のタブで切り替える
  （デスクトップの小さいウィンドウと同じ。[小さい画面](gui.md#小さい画面)）。幅が 720 pt より狭ければ、上の帯はメニュー（☰）・計算・元に戻す・探すを
  1 列にして入らない分は横に送り、左端のワークスペースの列は出さない（ワークスペースは ☰ の「表示」で替える）
- **数字のキーボード**: 数の欄（数の入った表のセル）に入力している間は数字のソフトキーボード（Android）。iOS の数字の
  キーボードには「−」が無く負の数を打てないので、iOS では普通のキーボードのまま
- **外したもの**: 別のウィンドウのパネル（モバイルのブラウザはウィンドウを並べられない）、ファイルのドラッグ＆ドロップ、キーの短縮の案内。
  重い計算（Huygens・非順次の MC・公差の MC）は残すが時間がかかる
- ページのスクロール・拡大・長押しの呼び出しの欄（文字選び）はブラウザでなく画面に渡す（index.html の canvas の `touch-action`）

確かめ方: `node scripts/web_mobile.mjs target/web out-dir`（Playwright の端末の真似。Pixel 7・iPhone 13・iPad (gen 7)）が、
起動までの時間・計算の Worker の版・狭い画面への切り替え・下のタブのタップ・1 本指の移動・ピンチを見て、端末ごとに画面を撮る。
Chromium の端末の真似は倍率（devicePixelRatio）を canvas の大きさに掛けないので、倍率 1 で真似る（実機では起きない）。
実機で確かめるのは Android の Chrome だけ。iOS Safari・iPad は Playwright の端末の真似（Chromium）だけで、実機と WebKit では
確かめていない。

| 端末の真似（2026-11-29、クラウドの Chromium） | 幅 × 高さ | 配置 | 起動（読み込み中の表示が消えるまで） | サンプルのシステムの解析まで | 計算の Worker |
|---|---|---|---|---|---|
| Pixel 7 | 412 × 839 | 1 エリアずつ | 0.2 秒 | 1.3 秒 | スレッドあり |
| iPhone 13 | 390 × 664 | 1 エリアずつ | 0.2 秒 | 1.5 秒 | スレッドあり |
| iPad (gen 7) | 810 × 1080 | 1 エリアずつ | 0.2 秒 | 2.2 秒 | スレッドあり |

配る大きさ（release の組み立て、wasm-opt 後）: 画面 24 MB、計算の 1 スレッドの版 30 MB（スレッドありの版は未計測で、同じ中身）、日本語フォント 2.8 MB。
`PROFILE=ci` で組んだスレッドありの版は、計算の途中で落ちることがある（RuntimeError: unreachable。release では起きない）。
Web 版の確かめは release で組む。
スレッドありの版は共有メモリの上限を 4 GiB で作るので、予約できない端末（iOS で起きることがある）では
1 スレッドの版に戻る（worker.js。解析の中断・進み具合は効かない）。

## ブラウザに残すもの

| もの | 残す所 | 消すとき |
|---|---|---|
| 読み込んだファイル（`/uploads/`）・ユーザーカタログ（`/user/catalogs/`） | IndexedDB（`lensbench` の `files`）。書いた・消したらすぐ写す（`web_store.rs`）。容量の上限などで残せなかったら下の行と注意の一覧に出し、残すファイルが次に変わったときにもう一度写す | ファイル → 「ブラウザに残したファイルを消す」 |
| 設定（ガラス・レンズのフォルダ、最近のファイル、並び、見た目） | localStorage（eframe。2 秒ごと） | ブラウザのサイトデータの削除 |

ページを開き直すと、残したファイルを起動の前に保管場所へ戻し、最近のファイルの先頭がその中にあればそれを開く
（無ければサンプル）。ユーザーカタログは `/user/catalogs/` に保存し（カタログに保存のウィンドウのデフォルト）、最初に保存したときに
レンズのフォルダに足す。ウィンドウの「⬇」でファイルとしてダウンロードできる。ブラウザが認めれば
`navigator.storage.persist()` で消されにくくする。

## 端末をまたいで合わせる保管場所（別の入口だけ）

公開版（GitHub Pages）にはサーバーも認証も無いので、ブラウザに残すファイルはその端末のブラウザの中だけ。別の入口
（`lensbench-web` を依存にした wasm のクレート）が `Extra::file_store` に保管場所の URL（同じサイトの口）を渡すと、
上の `/uploads/`・`/user/` のファイルをその保管場所と合わせ、別の端末の Web 版でも同じものを開ける（`web_remote.rs`）。

- 手元（IndexedDB）が主。起動したとき・ファイルを変えて 3 秒後・ページが前に出たとき・前に出ている間は 1 分ごとに合わせる。
  つながらなければ手元だけで動き、次の機会に合わせ直す（エラーは下の行に出る）
- 前に合わせたときの保管場所の版と中身の指紋を localStorage（`lensbench-remote-synced`。一覧の答えに見出し `X-Store-User`
  （ユーザーの印）があれば `lensbench-remote-synced:<印>` でユーザーごと）に覚え、どちらで変わったかを決める。印が前に合わせた人から
  替わったら（同じブラウザで別の人がログインし直した）、前の人と合わせたままの手元のファイルは消し（前の人の保管場所にある）、
  前の人の送っていない分は預かって次の人の保管場所へ送らない（前の人がログインし直すと合わせる）
  （`remote_plan.rs`）。片方だけで変わったらその分を写し（消したなら消す）、両方で直したら保管場所の分を元の名前に、
  この端末の分を「（衝突 日時）」を付けた名前の写しにして、両方に残す（自動では混ぜない）。片方が消し、もう片方が直したら
  直した方を残す
- 保管場所の約束（HTTP、パスは保管場所の中の相対 `uploads/a.zmx`）: `GET <url>/` → `[{"path","etag","size"}]`、
  `GET <url>/<パス>` → 中身（`ETag` が版）、`PUT <url>/<パス>` は `If-Match: <版>`（新しく作るときは `If-None-Match: *`）で
  合わなければ 412・合えば `{"etag"}`、`DELETE <url>/<パス>` は `If-Match: <版>`。誰の保管場所かは保管場所の側が
  ログインで決める
- 確かめ: `node scripts/web_sync.mjs target/web`（保管場所をメモリで真似て、2 つのブラウザで片方の書いたファイルが届くこと、
  両方で直すと衝突の写しが両方に残ることを見る。試験用の口 `test_file_store` で保管場所を渡す）

## Google Drive・OneDrive を開く・保存する

組み立てのときにクライアント ID を渡すと、「ファイル」のメニューに「Google Drive から開く…」「Google Drive に保存…」
（OneDrive も同じ）が出る。渡さなければ出ない。サーバーは要らない（GitHub Pages の版でも動く）。

- ログインはこのブラウザの中だけ。アプリが読み書きするのは、ファイルのウィンドウ（Google Picker・OneDrive の File Picker）で
  選んだファイルと、アプリが保存したファイルだけ。与える権限はサービスで違う: Drive の `drive.file` はその分だけに
  限られるが、OneDrive の Graph の `Files.ReadWrite` は OneDrive の全部のファイルに届く（選んだファイルだけに限る
  権限が個人のアカウントに無いため。アプリが他のファイルに触れないのはアプリの作りによる）
- Google はトークンを URL の `#` で受ける形（暗黙のフロー）。Google の「ウェブ アプリケーション」のクライアントは
  認可コードの交換にクライアントの秘密を求め、秘密をブラウザに置けないため。トークンは 1 時間で切れ、更新のトークンは無い。
  Microsoft は SPA として認可コード＋PKCE（秘密は要らない）
- トークンはページのメモリだけに置き、ディスクには書かない。期限が切れたら、次に保存するときにログインのウィンドウをもう一度出す
- 開いたファイルは `/cloud/<サービス>/<番号>/` に入る（ブラウザには残さない）。複数選ぶと同じフォルダに入る
  （参照する .zmx・カタログを一緒に開く）。保存（Ctrl+S）すると元のファイルへ送る。送る前に版（Drive は
  `version`、OneDrive は `eTag` と `If-Match`）を確かめ、開いた後にほかで直されていたら上書きせず、同じフォルダに
  「（衝突 日時）」の写しを作り、以後はその写しへ保存する
- 「… に保存」は新しく作る（開いているファイルが同じサービスのものならそのフォルダ、無ければ一番上）
- 裏で同期はしない（開く・保存の先として選ぶだけ）
- ページは cross-origin isolated（スレッドの版に要る）なので、ログインとファイルのウィンドウは別のウィンドウ `cloud.html`
  （COOP・COEP を付けない。`_headers`・`coi.js` で外す）で出し、トークンと選んだファイルを BroadcastChannel で本体へ返す。
  読み書きは本体から各サービスの API を CORS で呼ぶ。ポップアップを止めているとログインできない（下の行に出る）

組み立ての設定（`scripts/build_web.sh` に環境変数で渡す。GitHub Actions で組むときは、リポジトリの Settings ▸ Secrets and
variables ▸ Actions ▸ Variables に同じ名前の変数を作り、ワークフローが環境変数に渡す。別の入口は `Extra::cloud` でも渡せる）:

| 環境変数 | 中身 |
|---|---|
| `LENSBENCH_GOOGLE_CLIENT_ID` | Google Cloud の OAuth クライアント ID（種類は「ウェブ アプリケーション」） |
| `LENSBENCH_GOOGLE_API_KEY` | Google Picker の API キー |
| `LENSBENCH_GOOGLE_APP_ID` | Google Cloud のプロジェクトの番号（Picker で選んだファイルに `drive.file` で触れるのに要る） |
| `LENSBENCH_ONEDRIVE_CLIENT_ID` | Microsoft Entra のアプリ（アプリケーション）の ID |

どれもブラウザに出る値で、秘密ではない（クライアントの秘密は使わない）。

Google の登録:

1. Google Cloud Console でプロジェクトを作り、「Google Drive API」と「Google Picker API」を有効にする
2. OAuth 同意画面を作る（スコープは `https://www.googleapis.com/auth/drive.file` だけ）。ユーザーの種類は「外部」
   （「内部」は Google Workspace の組織の人だけで、個人の Gmail は `org_internal` で止まる）。自分だけで使うなら
   公開ステータスを「テスト中」のままにして、テストユーザーに自分を足す
3. 認証情報で OAuth クライアント ID（ウェブ アプリケーション）を作る。「承認済みの JavaScript 生成元」にページの
   オリジン、「承認済みのリダイレクト URI」にログインのウィンドウの URL（下の注意）を足す
4. 認証情報で API キーを作り、Google Picker API と HTTP リファラー（ページのオリジン）に限る
5. 組み立ての設定に入れる: OAuth のクライアント ID を `LENSBENCH_GOOGLE_CLIENT_ID`、API キーを `LENSBENCH_GOOGLE_API_KEY`、
   プロジェクトの番号（ダッシュボードの「プロジェクト情報」の「プロジェクト番号」）を `LENSBENCH_GOOGLE_APP_ID`

リダイレクト URI は、ログインのウィンドウがブラウザのアドレス欄で実際に開く URL（`?` より前）と一字一句同じにする。
GitHub Pages では `<ページの URL>/cloud.html`、Cloudflare Pages は `.html` を外した URL に転送するので
`<ページの URL>/cloud`。迷ったら両方を足す。食い違うと Google は `redirect_uri_mismatch`、Microsoft は
「redirect_uri is not valid」で止まる。

Microsoft の登録:

1. Microsoft Entra 管理センター（か Azure ポータル）の「アプリの登録」で新しく登録する。アカウントの種類は
   「任意の組織のディレクトリ内のアカウントと個人の Microsoft アカウント」
2. プラットフォームに「シングルページ アプリケーション」を足し、リダイレクト URI にログインのウィンドウの URL（下の注意）を足す
3. API のアクセス許可に Microsoft Graph の委任された `Files.ReadWrite`・`offline_access`・`openid` を足す
   （個人のアカウントの File Picker は `OneDrive.ReadWrite` も求める）
4. 組み立ての設定に入れる: 「概要」の「アプリケーション（クライアント）ID」を `LENSBENCH_ONEDRIVE_CLIENT_ID`

確かめ: `node scripts/web_cloud.mjs target/web`（サービスの代わりに偽物を置いて、開く・保存・衝突の写し・新しく作るを
見る）。ログインとファイルのウィンドウは本物の ID で手で確かめる（Android の Chrome ではポップアップが新しいタブになる）。

## 中断と進み具合

計算の Web Worker が解析を回している間は、その Worker はメッセージを受けられない。スレッドありの版（`mt/`）では、
Worker が同じ wasm・同じ共有メモリの見張りのスレッド（`monitor.js`）を作り、その口（MessagePort）を画面に渡す。
画面は見張りを通して、回している解析の中断（システムを変えたとき。中断の印 `lensbench_core::par` を立てる）、
最適化・公差・レンズの差し替えの停止と進み具合（0.2 秒ごと）を頼む。要求には番号を付け、見張りは計算の側が回している
要求の番号が合うときだけ印を立てる（終わった要求の中断が次の要求に効かない）。
計算のほかのスレッドが panic や wasm の trap で止まると、計算の Web Worker はその返事を待ち続ける。見張りは進み具合の代わりに理由を返し、画面は
計算が止まったときと同じに、理由を出して次に開くときに Web Worker を作り直す。

## 別のウィンドウのパネル

見出しの「🗗」・表のタブの右クリック・カードの ☰ の「別のウィンドウに出す」（パレットの「別のウィンドウに出す」も同じ）で、そのパネルを
ブラウザの小さな別のウィンドウ（ポップアップ、`?panel=<id>&main=<番号>`）で開く。どのパネルも同じ出し方で、
ウィンドウを閉じる（ウィンドウの × か Ctrl+W）と、本体の元の場所に戻る。

- どのパネルの別のウィンドウも、元のタブの写しを持って自分で描く。解析のパネルの別のウィンドウ（`app/calc_panel.rs`）は自分の計算の Web Worker を持ち、
  同梱のデータも元のタブと同じに置いて、自分で計算して描く。元のタブからは、元のタブが読んだ文書（ファイルの中身と読み方）の
  写しを、システムが変わるたびに受けて読み直す（状態もそのまま使える）。
  文書が分からないときと写しを読めなかったときは、serve の save で書いた平たいシステムファイルを受ける（状態・
  ビームの経路は使えないと上の帯に出す）。パネルの設定は開いたときに元のタブから受け、ウィンドウで変えたら元のタブへ返す。
  別のウィンドウはブラウザに残さない（IndexedDB に書かない）。元のタブが裏に回ってブラウザに止められても、解析の別のウィンドウは動く
- 文書のパネル（プロパティ・レンズデータ・状態・レイアウト・部品・ガラス）の別のウィンドウは、解析の別のウィンドウと同じシステムの写しに
  加えて、システム（保存の形）とその後のシステムの書き換え（`app/edit.rs` の `Edit`）の写しを受け、自分で描く（`app/copy_panel.rs`）。
  元に戻す段の一覧（上の帯の履歴）も送る。ウィンドウでの操作（欄の書き換え・面の表の操作・元に戻す・保存など）はウィンドウでは当てず、
  操作の記録と同じ形で元のタブへ送る。文書を変えるのは元のタブだけで、当てた結果がまた写しで全部のウィンドウに届く（元に戻す段・
  保存・ファイルウィンドウも元のタブ）。ウィンドウで欄を書き換えている間（ポインタを押しているか入力欄にいる間）は、元のタブも元に戻す段を
  区切らない。図で選んだ要素・面の表の今のセル・「自動で更新」は見え方としてウィンドウの間で写す（どのウィンドウで選んでも揃う）。
  カタログの一覧はウィンドウが同梱データとブラウザの保管場所から自分で読む
- 受け渡しは BroadcastChannel `lensbench-panels`。元のタブごとの番号で分けるので、同じページを 2 つ開いても混ざらない
- 別のウィンドウを閉じると、パネルは元のタブの元の場所に戻る。元のタブを閉じると、別のウィンドウに
  その知らせを出す。ページを開き直したときは、別のウィンドウに出していたパネルも元の場所に戻す（ウィンドウはクリックしないと開けない）
- 実行のカードと表（最適化・公差・レンズの差し替え・ズーム・温度の状態を作る・非順次の追跡・迷光の PST・ゴースト）の別のウィンドウは、実行の設定（種類・表の行・欄の値）を元のタブと写し合い
  （`app/tool_copy.rs`。ウィンドウで変えた設定は元のタブへ、元のタブで変えた設定はウィンドウへ）、走り（実行の履歴・進み具合・結果・エラー）を
  元のタブから受ける。実行・停止・「適用」「適用を取り消す」などは元のタブへ送り、計算は元のタブだけで回す（二重に回さない）。
  走っている間、ウィンドウは 0.2 秒ごとに知らせを送り、元のタブはそれを合図に進み具合を返す（裏に回っていても）。設定のファイルの
  読み書きと結果の保存はウィンドウでする
- ウィンドウの側の運び（`web_tabs.rs` の `Link`）は差し替えられる形にしてある（今は BroadcastChannel と `postMessage`）
- 別のウィンドウに出したパネルの制限: そこから文書を開くファイルウィンドウは出ない（文書を開くのは元のタブで、ブラウザは元のタブでの
  操作でないと開かせない。ファイルは元のタブで開く）。ウィンドウをまたぐドラッグはできない
- ブラウザがポップアップを止めたら、ページの中のウィンドウに出す
- ブラウザは見えていないタブの画面（requestAnimationFrame）を回さないが、メッセージは届く。ウィンドウから届いた操作は、元のタブが
  裏に回っている間は、別のウィンドウの知らせと計算の Worker の結果を合図に、描かない処理（結果の受け取り・システムの作り直し）と
  写しの送り出しを回す（`web_bg.rs`）。合図の無い間は回らないので、別のウィンドウは 2 秒ごと（長い計算が走っている間は 0.2 秒ごと）に
  知らせを送る

**新しい機能でファイルを読み書きするときは `std::fs` ではなく `lensbench_core::vfs` を通す。** 一時フォルダは
`vfs::temp_dir()`（wasm の `std::env::temp_dir` は panic）。保存先は `crate::files::FileDialog::save_file`、
開くのは `crate::files::open(id, start, ..)`（Web 版は選び終わった後のフレームで返るので、毎フレーム同じ id で呼ぶ）。
スレッドを作るときは wasm を分ける。計算の状態（serve のシステムなど）は Web Worker の中にあるので、画面の側から
`lensbench_engine` の場を直に呼ばず `Worker` に要求を出す。CI の `web` ジョブ（wasm の clippy と起動確認）で
漏れが分かる。

## ビルド

```sh
rustup target add wasm32-unknown-unknown
rustup toolchain install nightly-2026-10-15 -c rust-src -t wasm32-unknown-unknown  # mt/ の版（THREADS=0 で作らない）
cargo install wasm-bindgen-cli --version <Cargo.lock の wasm-bindgen の版>
python -m pip install fonttools
scripts/build_web.sh target/web      # 配る形のフォルダ
cd target/web && python -m http.server 8000   # http://localhost:8000/ で開く
node scripts/web_smoke.mjs target/web shot.png  # 起動確認（npm の playwright が要る）
```

プロジェクトが参照する .zmx・カタログは、開くときに一緒に選ぶと同じフォルダに入る。

simd128 の経路（Zernike のフィッティングの AᵀA）の試験は、wasm32-wasip1 で作って wasmtime で回す（CI の web ジョブも同じ。
Node 22 の WASI は .wasm によって SIGSEGV で落ちることがあるので使わない）:

```sh
rustup target add wasm32-wasip1
RUSTFLAGS="-C target-feature=+simd128" CARGO_TARGET_WASM32_WASIP1_RUNNER="wasmtime run --dir . --dir $PWD::$PWD" \
  cargo test -p lensbench-core --lib --target wasm32-wasip1 column_basis_and_gram_match_the_row_forms
```

同梱するサンプルは `crates/lensbench-web/build.rs` が集める: 公開用ガラス `tests/glass`、例題のレンズ
`examples/lenses`、例題のプロジェクト `examples/projects`、`tests/refs/*/system.zmx`。
ベンダーのカタログ（AGF・ZMF・コーティングの表）は同梱しない。

## 公開（GitHub Pages、誰でも見られる）

公開側のビルド（同梱は公開用のサンプルだけ）は、main への push ごとに `.github/workflows/pages.yml` が
GitHub Pages の `/app/`（https://masa-iwm.github.io/lensbench/app/ ）に置く（根はこのドキュメント）。初回だけ、リポジトリの
Settings → Pages → Build and deployment → Source を「GitHub Actions」にする。

GitHub Pages は COOP/COEP のヘッダーを付けられないので、index.html がヘッダーを付け直す Service Worker
（`coi.js`）を入れて 1 回だけ読み直す。それでも cross-origin isolated にならなければ 1 スレッドの版で動く。

## 3 つの wasm

`scripts/build_web.sh` は wasm を 3 つ作る。画面用と計算用は別の wasm で、`lensbench-web` の feature
（`gui`・`worker`）で分ける。片方だけにすると、使わない側のコードがリンクで落ちる。どちらを使うかは
index.html と worker.js が決める。

外のクレートの拡張を足した Web 版は、`CRATE`（パッケージ名）と `MANIFEST`（その Cargo.toml）を渡すと同じ 3 つを
そのクレートで作る（出力の名前は `lensbench_web.js` のまま。[ライブラリ（Rust）](rust.md) の「拡張の約束」）。

- そのまま（stable、`gui`）: 画面（index.html）。JS の口 `start` だけ
- `worker/`（stable、`worker`）: 計算の Web Worker の 1 スレッドの版。どこでも動く
- `mt/`（nightly、atomics・共有メモリ、`worker`）: 計算の Web Worker（serve と同じ要求を受ける方）が rayon のスレッドを
  `navigator.hardwareConcurrency`（16 まで）本作る。下書きの Worker は `worker/` のまま逐次。
  `mt/` を読めないか、スレッドを作れない（`initThreadPool` が失敗する）ときは、Worker が `worker/` に戻して 1 スレッドで回す

画面はカタログのファイルを読まない（前もって作った一覧だけは別。下の段落）。カタログの一覧（`glasses`・`lenses`）・フォルダの様子（`folders`、ガラスのフォルダの
AGF の名前と見つからないフォルダ）・品の STEP と簡易外形の照合（serve の `cad_step`。画面が共有の保管場所から取ってキャッシュの `/cad` に入れた後）は下書きの Worker に頼む。別の入口が
足すファイルの束（`Extra::packs`、非公開版のメーカーのデータ）は 2 つの計算の Worker だけが読み、画面は読まない。
画面と Worker の保管場所は、変わったファイルだけを要求・返事と一緒に渡し合う。

カタログの一覧を出すまでの段ごとの時間は、試験用の口 `test_state()` の `lenses_ms` に出る（ブラウザのコンソールで
`JSON.parse((await import("./lensbench_web.js")).test_state()).lenses_ms`）。単位は ms で、`load` の `fetch`・`unpack` が Worker の
起動のときに束を取る・展開する時間、`worker` が一覧を作る時間、`trip` が頼んでから届くまで、`decode` が画面で返事を読む時間（`bytes` は
その大きさ。`trip` に入る）、`rows` が画面の行にする時間。`arrived` はページを開いてから返事を読み終えるまでで、`arrived − trip` が
一覧を頼んだ時刻。

前もって作った一覧（`Extra::lens_index`）があり、フォルダの並びがそれと同じなら、一覧は Worker の起動を待たずに画面が直接取る
（`worker` は 0、`fetch`・`unpack` はその一覧だけの分）。取れなければ下書きの Worker が、一覧の JSON を読まずに文のまま渡す。
フォルダを足している（ユーザーカタログなど）ときも Worker が答え、足した分だけを読む。

URL に `?st` を付けると 1 スレッドの版になる（比べるとき）。4 コアで P9 の MTF が 104 秒 → 31 秒（2026-11-09 の main、0.5.0 より前の測定）。
Web では `with_threads(Some(n))` も大域のプールを使う（スレッドを足せない）。

## 速さ

`scripts/web_bench.mjs` が、同じマシンでネイティブ（`lensbench serve`、1 スレッドと全コア）と Web 版（Chromium の中の
計算の Worker、`worker/` と `mt/`）に同じ要求を渡して、解析 1 回の時間を比べる（受け渡しと描画は含まない）。
`--design` を付けると、最適化（serve の `optimize`。C0 の曲率 6 つと間隔 3 つ、波面、12 輪、300 反復まで）も測る。

```sh
cargo build --release -p lensbench-cli
scripts/build_web.sh target/web
node scripts/web_bench.mjs target/web --systems A0,C0,A2,C1 --cmds spot,wavefront,mtf,psf --design --rounds 3
```

2026-12-07 の main（0.21.0 の開発版）、Xeon 2.1 GHz 4 コア（Linux、Chromium、wasm-opt なし）。時間 [ms] は 3 回の中央値:

| システム | 解析 | ネイティブ 1T | ネイティブ 4T | Web 1T | Web mt | Web 1T ÷ ネイティブ 1T | Web mt ÷ ネイティブ 4T |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| A0 | spot | 0.32 | 0.45 | 1.21 | 1.20 | 3.75 | 2.68 |
| A0 | wavefront | 0.14 | 0.40 | 0.60 | 0.62 | 4.32 | 1.56 |
| A0 | mtf | 22.9 | 8.89 | 47.6 | 34.1 | 2.08 | 3.84 |
| A0 | psf | 50.1 | 39.9 | 60.3 | 65.4 | 1.20 | 1.64 |
| C0 | spot | 0.29 | 0.49 | 1.09 | 0.67 | 3.76 | 1.37 |
| C0 | wavefront | 0.14 | 0.39 | 0.40 | 0.41 | 2.87 | 1.05 |
| C0 | mtf | 1785 | 597 | 3214 | 846 | 1.80 | 1.42 |
| C0 | psf | 3789 | 1590 | 4697 | 2854 | 1.24 | 1.80 |
| C0 | optimize | 1927 | 799 | 2568 | 1849 | 1.33 | 2.31 |
| A2 | spot | 1.57 | 1.60 | 5.79 | 8.86 | 3.69 | 5.54 |
| A2 | wavefront | 0.17 | 0.33 | 0.38 | 0.30 | 2.17 | 0.90 |
| A2 | mtf | 49.9 | 19.3 | 89.1 | 51.3 | 1.79 | 2.65 |
| A2 | psf | 96.6 | 77.3 | 155 | 115 | 1.60 | 1.49 |
| C1 | spot | 1.97 | 2.24 | 5.24 | 3.75 | 2.66 | 1.68 |
| C1 | wavefront | 0.18 | 0.44 | 0.46 | 0.28 | 2.54 | 0.64 |
| C1 | mtf | 1630 | 536 | 2705 | 792 | 1.66 | 1.48 |
| C1 | psf | 2991 | 1270 | 3488 | 2272 | 1.17 | 1.79 |

重い計算（C0・C1 の MTF・PSF と最適化、1 回 1 秒以上）では、Web 版はネイティブの 1 スレッドで 1.2〜1.8 倍、全コアで 1.4〜2.3 倍の時間。
最適化は 1 スレッドで 1.3 倍、全コアで 2.3 倍。最適化のヤコビアン（解析的な微分）は確保の回数を少なくしてある。wasm の
確保は全体で 1 つの鍵なので、光線ごとに配列を作るとスレッドが取り合い、mt が 1 スレッドより遅くなっていた（0.20.0 の C0 で mt 2.8 秒）。
数 ms 以下の解析は、スレッドに分ける手間や時計の粗さで比がばらつく（Web の mt がかえって遅いこともある）。

光線のまとめ追跡は、wasm では f64x2（simd128）の命令を名指しして 8 本ずつ追う（LLVM は wasm ではまとめ追跡の
ループをベクトル化しないため）。結果は 1 本ずつの追跡とビットまで同じ（CI の web ジョブで wasm の試験を wasmtime で回して確かめる）。
光線の多い解析（`--cmds spot:rings=100,wavefront:n=512`）の Web 1T は、この変更の前後で次のとおり（2026-11-10、同じマシン、
5 回の中央値 [ms]）:

| システム | 解析 | 前 | 後 |
| --- | --- | ---: | ---: |
| A0 | spot rings=100 | 91 | 95 |
| A0 | wavefront n=512 | 182 | 173 |
| C0 | spot rings=100 | 114 | 107 |
| C0 | wavefront n=512 | 235 | 216 |
| D0 | spot rings=100 | 63 | 60 |
| D0 | wavefront n=512 | 150 | 103 |
| E0 | spot rings=100 | 136 | 83 |
| E0 | wavefront n=512 | 174 | 114 |

追跡だけ（`cargo run --release --example bench`、1 コア）では wasm（wasmtime・Node）がネイティブの約 0.7〜1.0 倍（前は 0.55〜0.9 倍）。
MTF・PSF は追跡が律速でないので変わらない。

## 公開（Cloudflare Pages ＋ Cloudflare Access、限定公開）

配る形のフォルダはそのまま Cloudflare Pages に置ける。`_headers` で COOP/COEP を付ける（並列化に要る）。
閲覧できる人は Cloudflare Access で限る。限定公開の版（非公開のカタログを同梱した版）の配備の手順はこのリポジトリには無い。

## 別の入口（カタログ・プラグインを足した版）

この crate（`lensbench-web`）を依存にした wasm の crate を作り、`#[wasm_bindgen(start)]` でカタログの形式・
プラグインを登録して `lensbench_web::set_extra` で同梱するファイルとガラス・レンズのフォルダを足す。JS の口
（`start`・`worker_*`・`monitor_*`）とページ（`web/` の index.html・worker.js・monitor.js）はこの crate のものを
そのまま使う。wasm-bindgen の出力の名前は `--out-name lensbench_web` にそろえる。
