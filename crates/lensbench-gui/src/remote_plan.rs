//! 端末をまたいで合わせる置き場の決め方: 置き場の一覧・前に合わせた版・手元のファイルから、
//! パスごとに取る・送る・消す・衝突を決める。画面にも置き場の通信にも触らない（試験できるように分けた）。
//!
//! 手元が主。前に合わせたときの「置き場の版（ETag）と中身の指紋」を覚えておき、今の置き場の版・手元の指紋と
//! 比べてどちらで変わったかを見る:
//!
//! | 手元 | 置き場 | すること |
//! |---|---|---|
//! | 変わった | そのまま | 送る（手元で消したなら置き場でも消す） |
//! | そのまま | 変わった | 取る（置き場で消えたなら手元でも消す） |
//! | 変わった | 変わった | 衝突: 手元の分を写しの名前で残して送り、置き場の分を元の名前で取る（中身が同じなら覚え直すだけ）。片方が消しただけなら、消さなかった方を残す |

use std::collections::{BTreeMap, BTreeSet};

/// 置き場の一覧の 1 行
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub path: String,
    pub etag: String,
}

/// 前に合わせたときの、置き場の版と中身の指紋
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Synced {
    pub etag: String,
    pub hash: String,
}

/// パスごとにすること
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// 置き場の分を取って手元に置く
    Pull(String),
    /// 手元の分を送る。if_match は置き場の今の版（無ければ新しく作る）
    Push {
        path: String,
        if_match: Option<String>,
    },
    /// 置き場の分を消す（版が合うときだけ）
    DeleteRemote { path: String, etag: String },
    /// 手元の分を消す
    DeleteLocal(String),
    /// 両方で変わった（取って中身を比べ、違えば手元の分を写しの名前で残す）
    Conflict(String),
    /// 両方で消えた。覚えた版を忘れる
    Forget(String),
}

/// 中身の指紋（FNV-1a 64 bit、16 桁）。版をまたいで変わらない（std の Hasher は変わり得る）
pub(crate) fn hash(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &x in b {
        h ^= u64::from(x);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// すること。remote は置き場の一覧、synced は前に合わせた版、local は手元のファイルの指紋（どれも合わせる
/// フォルダの下だけ）
pub(crate) fn plan(
    remote: &[Entry],
    synced: &BTreeMap<String, Synced>,
    local: &BTreeMap<String, String>,
) -> Vec<Step> {
    let rmap: BTreeMap<&str, &str> = remote
        .iter()
        .map(|e| (e.path.as_str(), e.etag.as_str()))
        .collect();
    let paths: BTreeSet<&str> = rmap
        .keys()
        .copied()
        .chain(synced.keys().map(String::as_str))
        .chain(local.keys().map(String::as_str))
        .collect();
    let mut out = Vec::new();
    for p in paths {
        let r = rmap.get(p).copied();
        let s = synced.get(p);
        let l = local.get(p).map(String::as_str);
        let local_changed = l != s.map(|s| s.hash.as_str());
        let remote_changed = r != s.map(|s| s.etag.as_str());
        let path = p.to_string();
        let step = match (local_changed, remote_changed) {
            (false, false) => continue,
            (true, false) => match (l, r) {
                (Some(_), r) => Step::Push {
                    path,
                    if_match: r.map(String::from),
                },
                (None, Some(r)) => Step::DeleteRemote {
                    path,
                    etag: r.to_string(),
                },
                (None, None) => Step::Forget(path),
            },
            (false, true) => match r {
                Some(_) => Step::Pull(path),
                None if l.is_some() => Step::DeleteLocal(path),
                None => Step::Forget(path),
            },
            (true, true) => match (l, r) {
                (None, None) => Step::Forget(path),
                // 手元で消し、置き場で直した: 直した方を残す
                (None, Some(_)) => Step::Pull(path),
                // 置き場で消し、手元で直した（か手元だけにある）: 手元の分を新しく送る
                (Some(_), None) => Step::Push {
                    path,
                    if_match: None,
                },
                (Some(_), Some(_)) => Step::Conflict(path),
            },
        };
        out.push(step);
    }
    out
}

/// 衝突した手元の分を残す名前: `<名前>（衝突 <日時>）.<拡張子>`（stamp は「2026-11-29 1030」など）。
/// 同じ名前が taken にあれば番号を足す
pub(crate) fn conflict_name(path: &str, stamp: &str, taken: impl Fn(&str) -> bool) -> String {
    let (dir, file) = match path.rfind('/') {
        Some(i) => (&path[..=i], &path[i + 1..]),
        None => ("", path),
    };
    let (stem, ext) = match file.rfind('.') {
        Some(i) if i > 0 => (&file[..i], &file[i..]),
        _ => (file, ""),
    };
    let word = crate::i18n::tr("conflict");
    for n in 1.. {
        let tag = if n == 1 {
            format!("{word} {stamp}")
        } else {
            format!("{word} {stamp} {n}")
        };
        let p = format!("{dir}{stem}（{tag}）{ext}");
        if !taken(&p) {
            return p;
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(p: &str, t: &str) -> Entry {
        Entry {
            path: p.into(),
            etag: t.into(),
        }
    }
    fn s(t: &str, h: &str) -> Synced {
        Synced {
            etag: t.into(),
            hash: h.into(),
        }
    }

    #[test]
    fn plan_covers_each_case() {
        let remote = vec![
            e("same", "1"),
            e("pushed", "1"),
            e("pulled", "2"),
            e("conflict", "2"),
            e("del_local_edit_remote", "2"),
            e("new_remote", "1"),
            e("del_here", "1"),
        ];
        let synced: BTreeMap<String, Synced> = [
            ("same", s("1", "a")),
            ("pushed", s("1", "a")),
            ("pulled", s("1", "a")),
            ("conflict", s("1", "a")),
            ("del_local_edit_remote", s("1", "a")),
            ("del_remote", s("1", "a")),
            ("del_both", s("1", "a")),
            ("del_here", s("1", "a")),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let local: BTreeMap<String, String> = [
            ("same", "a"),
            ("pushed", "b"),
            ("pulled", "a"),
            ("conflict", "b"),
            ("del_remote", "a"),
            ("new_local", "c"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let got = plan(&remote, &synced, &local);
        let want = vec![
            Step::Conflict("conflict".into()),
            Step::Forget("del_both".into()),
            Step::DeleteRemote {
                path: "del_here".into(),
                etag: "1".into(),
            },
            Step::Pull("del_local_edit_remote".into()),
            Step::DeleteLocal("del_remote".into()),
            Step::Push {
                path: "new_local".into(),
                if_match: None,
            },
            Step::Pull("new_remote".into()),
            Step::Pull("pulled".into()),
            Step::Push {
                path: "pushed".into(),
                if_match: Some("1".into()),
            },
        ];
        assert_eq!(got, want);
    }

    /// 2 台目の最初: 両方にあって覚えた版が無いのは衝突（取って中身を比べる）
    #[test]
    fn first_sync_with_both_is_conflict() {
        let local = [("a".to_string(), "x".to_string())].into_iter().collect();
        assert_eq!(
            plan(&[e("a", "1")], &BTreeMap::new(), &local),
            vec![Step::Conflict("a".into())]
        );
    }

    #[test]
    fn conflict_names() {
        crate::i18n::set(crate::i18n::Lang::En);
        let n = conflict_name("/uploads/a.zmx", "2026-11-29 1030", |_| false);
        assert_eq!(n, "/uploads/a（conflict 2026-11-29 1030）.zmx");
        let n = conflict_name("/uploads/a.zmx", "t", |p| p.ends_with("t）.zmx"));
        assert_eq!(n, "/uploads/a（conflict t 2）.zmx");
        assert_eq!(
            conflict_name("noext", "t", |_| false),
            "noext（conflict t）"
        );
    }

    #[test]
    fn hash_is_stable() {
        assert_eq!(hash(b""), "cbf29ce484222325");
        assert_ne!(hash(b"a"), hash(b"b"));
    }
}
