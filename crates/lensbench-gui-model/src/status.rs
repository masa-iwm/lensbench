//! 下の状態の行: 誤りの文を画面の言葉にし、誤りの符号ごとの対処の案内を添える。知らせの履歴と、行に添える説明の文も

use std::path::Path;

use lensbench_core::error::code;
use lensbench_gui_base::i18n::{n_, tr};

use crate::missing_glass::screen_words;

/// 履歴に残す数
const PAST: usize = 20;

/// 「自動で更新」の切り替えの説明
pub const AUTO_TIP: &str = n_("Auto update: recompute the result cards on every change");
/// 版の字の説明
pub const VERSION_TIP: &str = n_("Click to copy the version");

/// 呼び出しの誤り: 文と、計算の側の誤りの符号（`lensbench_core::error::code` の値か種類の名前、
/// 無ければ None）。画面は符号で案内を選ぶ（[`hint`]）
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CallErr {
    pub message: String,
    pub code: Option<String>,
}

impl CallErr {
    /// 符号 c の誤り
    pub fn coded(message: impl Into<String>, code: impl Into<String>) -> CallErr {
        CallErr {
            message: message.into(),
            code: Some(code.into()),
        }
    }

    /// 符号が c か
    pub fn is(&self, c: &str) -> bool {
        self.code.as_deref() == Some(c)
    }

    /// 文の前に、どこの誤りか（ファイル・カードの名前）を付ける
    pub fn at(self, place: impl std::fmt::Display) -> CallErr {
        CallErr {
            message: format!("{place}: {}", self.message),
            ..self
        }
    }
}

impl std::fmt::Display for CallErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::ops::Deref for CallErr {
    type Target = str;
    fn deref(&self) -> &str {
        &self.message
    }
}

impl From<String> for CallErr {
    fn from(message: String) -> Self {
        CallErr {
            message,
            code: None,
        }
    }
}

impl From<&str> for CallErr {
    fn from(m: &str) -> Self {
        m.to_string().into()
    }
}

/// 符号を使わない所へ
impl From<CallErr> for String {
    fn from(e: CallErr) -> String {
        e.message
    }
}

impl From<lensbench_core::Error> for CallErr {
    fn from(e: lensbench_core::Error) -> Self {
        CallErr::coded(
            e.message()
                .map(str::to_string)
                .unwrap_or_else(|| e.to_string()),
            e.code(),
        )
    }
}

/// 計算の側の誤りの符号ごとの対処の案内。符号の無い誤り・案内の要らない符号は None
fn hint(e: &CallErr) -> Option<&'static str> {
    let h = match e.code.as_deref()? {
        code::FILE_NOT_FOUND | code::IS_FOLDER | "io" => {
            "Check that the file exists and its name and folder are right"
        }
        // [`screen_words`] が文に足していれば出さない
        code::GLASS_NOT_FOUND => "(add glass catalogs in File > Catalog folders…)",
        code::LENS_NOT_FOUND if e.contains(lensbench_core::catalog::DIRS_HINT) => return None,
        code::LENS_NOT_FOUND => {
            "Check the catalog and part number (add lens catalogs in File > Catalog folders…)"
        }
        code::STATE_NOT_FOUND | code::BLOCK_NOT_FOUND => {
            "The project may have been changed elsewhere; reopen it"
        }
        code::PUPIL_VIGNETTED => {
            "Rays in the pupil don't reach the image: check the aperture, fields and surface semi-diameters"
        }
        code::CHIEF_RAY_MISSED => {
            "The chief ray doesn't reach the image: turn on ray aiming (system properties), or check the fields and the surface semi-diameters"
        }
        code::ALL_VIGNETTED => {
            "All rays of the field are vignetted: check the apertures, the mechanical parts (system properties) and the fields"
        }
        code::OPD_REFERENCE_MISSED => {
            "The image surface is far from the focus: move it to the focus, or turn on Afocal for the image space (system properties)"
        }
        "not_implemented" => {
            "Not supported yet: the manual lists the supported surfaces and items (Reading .zmx files)"
        }
        _ => return None,
    };
    Some(tr(h))
}

/// 計算の側の誤りの文から、画面の利用者に関係の無い内部の言葉を外す（「operation 1: 」、文書を書いた作業のフォルダ
/// `work` の場所、カタログの渡し方の命令の名前）
pub fn plain(e: &str, work: Option<&Path>) -> String {
    let mut t = e.to_string();
    // 編集の操作の番号（1 つだけ送ったときは要らない）
    for p in ["操作 1: ", "operation 1: "] {
        if let Some(rest) = t.strip_prefix(p) {
            t = rest.to_string();
        }
    }
    // 前置きを先に外す（作業のファイルの場所の前に付く）
    t = t.replace("不正: ", "").replace("invalid: ", "");
    if work.is_some_and(|w| t.starts_with(&*w.to_string_lossy())) {
        if let Some((_, rest)) = t.split_once(".json: ") {
            t = rest.to_string();
        }
    }
    screen_words(&t)
}

/// 下の行の誤り `text` が、カードの誤り `e` を伝えた物か（下の行の文は [`plain`] を通してあり、頭にカードの名前が付く）
pub fn tells(text: &str, e: &str, work: Option<&Path>) -> bool {
    text.contains(&plain(&lensbench_core::i18n::tr(e), work))
}

/// 下の行の知らせ
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Said {
    pub text: String,
    pub error: bool,
    /// 誤りの対処の案内と符号
    pub hint: Option<String>,
}

impl Said {
    /// ふつうの知らせ
    pub fn note(text: impl Into<String>) -> Said {
        Said {
            text: text.into(),
            ..Said::default()
        }
    }

    /// 画面の側の誤り（案内は無い）
    pub fn error(text: impl Into<String>) -> Said {
        Said {
            error: true,
            ..Said::note(text)
        }
    }

    /// 計算の側の誤り `e` を、画面の文 `text` で。案内は、文にもう入っていれば付けない
    pub fn failed(text: impl Into<String>, e: &CallErr) -> Said {
        let said = Said::error(text);
        let hint = hint(e).filter(|h| !said.text.contains(h));
        let code = e.code.as_deref().unwrap_or_default();
        Said {
            hint: hint.map(|h| format!("{h}\n[{code}]")),
            ..said
        }
    }

    /// 行を指したときの説明（行では切れるので、誤りは全文と案内も）
    pub fn tip(&self) -> String {
        let more = tr("Click for the full text and history");
        if !self.error {
            return more.into();
        }
        let hint = self.hint.as_ref().map(|h| format!("\n\n{h}"));
        format!("{}{}\n\n{more}", self.text, hint.unwrap_or_default())
    }
}

/// 履歴に足す（古い物から落とす）。空の文と、最後の物と同じ文は足さない
pub fn keep(past: &mut Vec<Said>, said: &Said) {
    let same = past.last().is_some_and(|p| p.text == said.text);
    if !said.text.is_empty() && !same {
        past.push(said.clone());
        past.drain(..past.len().saturating_sub(PAST));
    }
}
