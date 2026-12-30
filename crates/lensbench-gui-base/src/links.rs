//! 面の表と表計算の間で行き来する、ソルブ・ピックアップの字（表の部品にも表の列の作りにも依らない）。
//!
//! 値の列は数値のまま、右に「厚みのソルブ」のような列を足し、その値を決めているものを 1 つの字で書く。種類の名前から始める:
//!
//! - `marginal_height 0`、`edge 1.5 param=10`、`position 40 other=3`（値・param・参照する面。0 の param は省く）
//! - `macro NAME`（マクロのソルブ）
//! - `pickup 3 scale=-1 offset=0.5 from=t`（元の面と、既定と違うものだけ）
//!
//! 字は表示の言語に依らない。列は面の値の量の名前（[`quantity`]）で見分ける。面の番号は書いたとおりの面を指し、
//! 貼る行に合わせて動かさない。

use std::collections::BTreeMap;

use lensbench_core::param::Kind;
use lensbench_core::pickup::pick_kind_parse;
use lensbench_core::solves::{solve_kind_parse, SOLVE_KINDS};
use serde_json::{json, Value};

use crate::i18n::{tr, trf};
use crate::table_io::full;

/// 量 what の列の名前: 曲率半径は `c`（ピックアップの先は曲率）、材料は `dn`（`disp` は組にして扱う）、ほかはそのまま
/// （`t`・`semi`・`mech`・`k`・`coating`・`p1`・`x2y1`…）。列にならない量は None
pub fn quantity(what: &str) -> Option<&str> {
    match what {
        "r" => Some("c"),
        "c" | "t" | "dn" | "semi" | "mech" | "k" | "coating" => Some(what),
        w => {
            let parm = |w: &str| w.strip_prefix('p').is_some_and(|n| n.parse::<u8>().is_ok());
            // XY 多項式と Binary 1 の位相の項（x2y1・phx2y1）
            let xy = |w| matches!(pick_kind_parse(w), Ok(Kind::Xy(_) | Kind::Phase(_)));
            (parm(w) || xy(w)).then_some(w)
        }
    }
}

/// 量 what に置けるソルブの種類（マクロとピックアップのほか）
pub fn kinds(what: &str) -> impl Iterator<Item = &'static str> {
    let curv = match what {
        "c" => Some(true),
        "t" => Some(false),
        _ => None,
    };
    SOLVE_KINDS.iter().copied().filter(move |k| {
        curv.is_some_and(|c| solve_kind_parse(k, 0.0, 0.0, Some(0)).is_ok_and(|x| x.is_curv() == c))
    })
}

#[derive(Debug, Clone, PartialEq)]
enum Link {
    Solve {
        kind: String,
        value: f64,
        param: f64,
        other: Option<usize>,
    },
    Macro(String),
    Pickup {
        src: usize,
        scale: f64,
        offset: f64,
        from: Option<String>,
    },
}

/// serve の `surface` の 1 面（`solves`・`pickups`）から、量ごとの字
pub fn read(face: &Value) -> Vec<(String, String)> {
    let each = |k: &str| face[k].as_array().into_iter().flatten();
    let num = |v: &Value, or: f64| v.as_f64().unwrap_or(or);
    let at = |v: &Value| v.as_u64().map(|x| x as usize);
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let solves = each("solves").filter_map(|q| {
        let link = match text(&q["macro"]) {
            Some(name) => Link::Macro(name),
            None => Link::Solve {
                kind: text(&q["kind"])?,
                value: num(&q["value"], 0.0),
                param: num(&q["param"], 0.0),
                other: at(&q["other"]),
            },
        };
        Some((quantity(q["what"].as_str()?)?.to_owned(), link))
    });
    let pickups = each("pickups").filter_map(|q| {
        let what = quantity(q["what"].as_str()?)?.to_owned();
        let link = Link::Pickup {
            src: at(&q["src"])?,
            scale: num(&q["scale"], 1.0),
            offset: num(&q["offset"], 0.0),
            from: text(&q["from"]).filter(|f| *f != what),
        };
        Some((what, link))
    });
    let mut out: Vec<(String, String)> = Vec::new();
    for (what, link) in solves.chain(pickups) {
        if out.iter().all(|x| x.0 != what) {
            out.push((what, link.text()));
        }
    }
    out
}

impl Link {
    fn text(&self) -> String {
        let named = |t: &mut String, k: &str, v: String| *t += &format!(" {k}={v}");
        match self {
            Link::Solve {
                kind,
                value,
                param,
                other,
            } => {
                let mut t = format!("{kind} {}", full(*value));
                if *param != 0.0 {
                    named(&mut t, "param", full(*param));
                }
                if let Some(o) = other {
                    named(&mut t, "other", o.to_string());
                }
                t
            }
            Link::Macro(name) => format!("macro {name}"),
            Link::Pickup {
                src,
                scale,
                offset,
                from,
            } => {
                let mut t = format!("pickup {src}");
                if *scale != 1.0 {
                    named(&mut t, "scale", full(*scale));
                }
                if *offset != 0.0 {
                    named(&mut t, "offset", full(*offset));
                }
                if let Some(f) = from {
                    named(&mut t, "from", f.clone());
                }
                t
            }
        }
    }

    /// 面 `j`（`n` 面の系）の量 `what` に置く字を読む
    fn parse(text: &str, what: &str, j: usize, n: usize) -> Result<Link, String> {
        let text = text.trim();
        let (head, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        let head = head.to_ascii_lowercase();
        if head == "macro" {
            return match rest.trim() {
                "" => Err(tr("Choose the macro of the solve").into()),
                _ if matches!(what, "dn" | "coating") => {
                    Err(trf("{} is not a solve of this column", &[&head]))
                }
                name => Ok(Link::Macro(name.into())),
            };
        }
        let num = |t: &str| {
            t.parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or_else(|| trf("{} is not a number", &[&t]))
        };
        let face = |t: &str| match t.parse::<usize>() {
            Ok(s) if s < n && s != j => Ok(s),
            _ => Err(trf("{} is not another surface", &[&t])),
        };
        let unknown = |t: &str| trf("{} is not understood", &[&t]);
        let mut first = None;
        let mut named = BTreeMap::new();
        for w in rest.split_whitespace() {
            match w.split_once('=') {
                Some((k, v)) => {
                    if named.insert(k.to_ascii_lowercase(), v).is_some() {
                        return Err(unknown(w));
                    }
                }
                None if first.is_none() => first = Some(w),
                None => return Err(unknown(w)),
            }
        }
        let mut take = |k: &str| named.remove(k);
        let link = if head == "pickup" {
            let src = first
                .ok_or_else(|| tr("A pickup needs the source surface number").to_string())
                .and_then(face)?;
            Link::Pickup {
                src,
                scale: take("scale").map_or(Ok(1.0), num)?,
                offset: take("offset").map_or(Ok(0.0), num)?,
                from: take("from").map(str::to_owned).filter(|f| f != what),
            }
        } else if kinds(what).any(|k| k == head) {
            let other = take("other").map(face).transpose()?;
            if solve_kind_parse(&head, 0.0, 0.0, other).is_err() {
                return Err(trf("{} needs other=surface number", &[&head]));
            }
            Link::Solve {
                value: first.map_or(Ok(0.0), num)?,
                param: take("param").map_or(Ok(0.0), num)?,
                other,
                kind: head,
            }
        } else {
            return Err(trf("{} is not a solve of this column", &[&head]));
        };
        match named.keys().next() {
            Some(k) => Err(unknown(k)),
            None => Ok(link),
        }
    }

    fn put(&self, j: usize, what: &str) -> Vec<Value> {
        match self {
            Link::Solve {
                kind,
                value,
                param,
                other,
            } => {
                let mut op = json!({"op": "add_solve", "surface": j, "kind": kind, "value": value, "param": param});
                if let Some(o) = other {
                    op["other"] = json!(o);
                }
                vec![op]
            }
            Link::Macro(name) => {
                let kind = match what {
                    "c" => "macro_curv",
                    "t" => "macro_thick",
                    w => {
                        return vec![
                            json!({"op": "add_macro_solve", "surface": j, "macro": name, "what": w}),
                        ]
                    }
                };
                vec![json!({"op": "add_solve", "surface": j, "kind": kind, "macro": name})]
            }
            Link::Pickup {
                src,
                scale,
                offset,
                from,
            } => pickup_set(what)
                .iter()
                .map(|w| {
                    let mut op = json!({"op": "add_pickup", "dst": j, "src": src, "what": w,
                                        "scale": scale, "offset": offset});
                    if let Some(f) = from {
                        op["from"] = json!(f);
                    }
                    op
                })
                .collect(),
        }
    }

    fn remove(&self, j: usize, what: &str) -> Vec<Value> {
        match (self, what) {
            (Link::Pickup { .. }, _) => pickup_set(what)
                .iter()
                .map(|w| json!({"op": "remove_pickup", "dst": j, "what": w}))
                .collect(),
            (_, "c" | "t") => vec![json!({"op": "remove_solve", "surface": j, "what": what})],
            _ => vec![json!({"op": "remove_macro_solve", "surface": j, "what": what})],
        }
    }
}

/// 量 what のピックアップで組にして足す・外す量（材料は屈折率のずれと分散）
pub fn pickup_set(what: &str) -> Vec<&str> {
    match what {
        "dn" => vec!["dn", "disp"],
        w => vec![w],
    }
}

/// 面 `j`（`n` 面の系）の量 `what` に置く字を確かめ、決まった形の字にして返す（空は外す）
pub fn check(text: &str, what: &str, j: usize, n: usize) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    Link::parse(text, what, j, n).map(|l| l.text())
}

/// 面の値を決めているものの替え方（値を書くなら、外した後・置く前）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Swap {
    pub remove: Vec<Value>,
    pub put: Vec<Value>,
}

impl Swap {
    /// 面 `j`（`n` 面の系）の量 `what` を、字 `old` から `new` にする操作（serve の edit）を足す（空は無し）
    pub fn add(
        &mut self,
        (j, n): (usize, usize),
        what: &str,
        old: &str,
        new: &str,
    ) -> Result<(), String> {
        let link = |t: &str| {
            (!t.is_empty())
                .then(|| Link::parse(t, what, j, n))
                .transpose()
        };
        let (old, new) = (link(old)?, link(new)?);
        self.remove
            .extend(old.iter().flat_map(|l| l.remove(j, what)));
        self.put.extend(new.iter().flat_map(|l| l.put(j, what)));
        Ok(())
    }
}

/// 一部のセルのコピーで覚えておくソルブ・ピックアップ。クリップボードの字は数値だけなので、同じ字を貼るときに付ける
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    text: String,
    cells: Vec<ClipCell>,
}

/// [`Clip`] のセル 1 つ（行・列は範囲の左上から）
#[derive(Debug, Clone, PartialEq)]
pub struct ClipCell {
    pub row: usize,
    pub col: usize,
    pub what: String,
    pub link: String,
}

impl Clip {
    /// 範囲を `text` としてコピーした。ソルブ・ピックアップが無ければ None
    pub fn new(text: &str, cells: Vec<ClipCell>) -> Option<Clip> {
        (!cells.is_empty()).then(|| Clip {
            text: norm(text),
            cells,
        })
    }

    /// 貼る字がこのコピーなら、そのセル
    pub fn cells(&self, text: &str) -> &[ClipCell] {
        if self.text == norm(text) {
            &self.cells
        } else {
            &[]
        }
    }
}

/// 改行の書き方と最後の改行の違いを除く
fn norm(t: &str) -> String {
    t.replace("\r\n", "\n").trim_end_matches('\n').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_solve_reads_back_from_its_text() {
        for (what, t) in [
            ("t", "marginal_height 0"),
            ("t", "edge 1.5 param=10"),
            ("t", "position 40 other=3"),
            ("t", "macro my macro"),
            ("c", "f_number 8"),
            ("c", "pickup 1 scale=-1 offset=0.5 from=t"),
            ("semi", "pickup 1"),
            ("mech", "macro M"),
            ("p2", "pickup 1 from=p1"),
        ] {
            assert_eq!(check(t, what, 4, 5).as_deref(), Ok(t));
        }
        assert_eq!(
            check(" Marginal_Height ", "t", 4, 5).unwrap(),
            "marginal_height 0"
        );
        assert_eq!(check("  ", "t", 4, 5).unwrap(), "");
        for (what, t) in [
            ("c", "marginal_height 0"),
            ("t", "position 40"),
            ("t", "pickup 4"),
            ("t", "pickup 9"),
            ("t", "pickup"),
            ("t", "macro"),
            ("t", "marginal_height x"),
            ("t", "marginal_height 0 zone=2"),
            ("t", "marginal_height 0 1"),
            ("t", "edge 0 param=1 param=2"),
            ("k", "edge 0"),
            ("coating", "macro A"),
        ] {
            assert!(check(t, what, 4, 5).is_err(), "{what} {t}");
        }
    }

    /// serve の形から読んだ字と、替える操作
    #[test]
    fn links_of_a_face_and_their_ops() {
        let v = read(&json!({
            "solves": [
                {"what": "t", "kind": "marginal_height", "value": 0.0, "param": 0.0, "other": null},
                {"what": "k", "kind": "macro", "value": 0.0, "param": 0, "other": null, "macro": "A"},
            ],
            "pickups": [
                {"what": "c", "src": 1, "scale": -1.0, "offset": 0.0, "from": "r"},
                {"what": "dn", "src": 1, "scale": 1.0, "offset": 0.0, "from": null},
                {"what": "disp", "src": 1, "scale": 1.0, "offset": 0.0, "from": null},
                {"what": "before_dx", "src": 1, "scale": 1.0, "offset": 0.0, "from": null},
            ],
        }));
        let want = [
            ("t", "marginal_height 0"),
            ("k", "macro A"),
            ("c", "pickup 1 scale=-1 from=r"),
            ("dn", "pickup 1"),
        ];
        assert_eq!(v, want.map(|(a, b)| (a.to_string(), b.to_string())));
        let mut s = Swap::default();
        s.add((3, 5), "dn", "pickup 1", "pickup 2").unwrap();
        s.add((3, 5), "k", "macro A", "").unwrap();
        s.add((2, 5), "t", "", "macro B").unwrap();
        assert_eq!(
            s.remove,
            [
                json!({"op": "remove_pickup", "dst": 3, "what": "dn"}),
                json!({"op": "remove_pickup", "dst": 3, "what": "disp"}),
                json!({"op": "remove_macro_solve", "surface": 3, "what": "k"}),
            ]
        );
        assert_eq!(
            s.put,
            [
                json!({"op": "add_pickup", "dst": 3, "src": 2, "what": "dn", "scale": 1.0, "offset": 0.0}),
                json!({"op": "add_pickup", "dst": 3, "src": 2, "what": "disp", "scale": 1.0, "offset": 0.0}),
                json!({"op": "add_solve", "surface": 2, "kind": "macro_thick", "macro": "B"}),
            ]
        );
    }

    #[test]
    fn a_clip_is_used_only_with_the_same_text() {
        let cell = || ClipCell {
            row: 0,
            col: 0,
            what: "t".into(),
            link: "marginal_height 0".into(),
        };
        let c = Clip::new("4\n5", vec![cell()]).unwrap();
        assert_eq!(c.cells("4\r\n5\r\n"), [cell()]);
        assert!(c.cells("4\n6").is_empty());
        assert!(Clip::new("4", vec![]).is_none());
    }
}
