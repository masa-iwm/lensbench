//! 日本語のフォント。同梱せず、OS のフォントを読む（GUI の画面と、書き出す PNG の図の文字が同じ物を使う）

/// Web 版: ページが読み込んだ日本語のフォントを置く場所（[`crate::vfs`] の置き場）
pub const WEB_FONT: &str = "/lensbench/fonts/jp.ttf";

/// 探すフォント（ファイル、.ttc の中の番号）。先に見つかったものを使う
const CANDIDATES: &[(&str, u32)] = &[
    // Web 版
    #[cfg(target_arch = "wasm32")]
    (WEB_FONT, 0),
    // Windows
    (r"C:\Windows\Fonts\YuGothM.ttc", 0),
    (r"C:\Windows\Fonts\meiryo.ttc", 0),
    (r"C:\Windows\Fonts\msgothic.ttc", 0),
    // Linux（CI・Linux で開くとき）
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
    ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 0),
    (
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        0,
    ),
    ("/usr/share/fonts/truetype/fonts-japanese-gothic.ttf", 0),
    ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
    // macOS
    ("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", 0),
];

/// 読んだフォント
pub struct Found {
    pub path: String,
    pub bytes: Vec<u8>,
    /// .ttc の中の番号
    pub index: u32,
}

/// 日本語のフォント（`LENSBENCH_GUI_FONT` で好きな .ttf・.otf・.ttc の最初を選べる）。無ければ None
pub fn japanese() -> Option<Found> {
    let read = |path: String, index| {
        let bytes = crate::vfs::read(&path).ok()?;
        Some(Found { path, bytes, index })
    };
    let own = std::env::var("LENSBENCH_GUI_FONT").ok();
    let windir = std::env::var("WINDIR").ok();
    own.and_then(|p| read(p, 0)).or_else(|| {
        CANDIDATES.iter().find_map(|(path, index)| {
            // Windows のフォルダが C: でないときにも探す
            let p = match (&windir, path.strip_prefix(r"C:\Windows")) {
                (Some(w), Some(rest)) => format!("{w}{rest}"),
                _ => path.to_string(),
            };
            read(p, *index)
        })
    })
}
