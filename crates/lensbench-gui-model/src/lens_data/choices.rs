//! 種類・ガラス・膜の列の候補と、ガラスの欄に入れられる字

use lensbench_gui_base::choices::{by_name, Named};
use lensbench_gui_base::i18n::{tr, trf};

use super::{type_matches, Col, Row, TYPE_NAMES};

/// ガラスの候補（GUI のガラスカタログの名前と、カタログ・nd・νd の説明）
#[derive(Debug, Clone, PartialEq)]
pub struct GlassChoice {
    pub name: String,
    pub desc: String,
}

impl Named for GlassChoice {
    fn name(&self) -> &str {
        &self.name
    }
    fn desc(&self) -> &str {
        &self.desc
    }
}

/// 打った字 text で絞った一覧の候補 name を、選ばずに決めたときに当てるか: 種類は当てる、ガラスは打った字で始まる候補（ほかは
/// 打った字のまま）。膜はどんな名前も書けるので、同じ名前の候補だけ（打った字で始まる別の膜に替えない）
pub fn takes_choice(col: Col, name: &str, text: &str) -> bool {
    let q = text.trim();
    match col {
        Col::Type => true,
        Col::Coating => name.eq_ignore_ascii_case(q),
        Col::Material => !q.is_empty() && name.to_uppercase().starts_with(&q.to_uppercase()),
        _ => false,
    }
}

/// この系の行が列 col（材料・膜）で使っている名前
pub fn used_names(rows: &[Row], col: Col) -> Vec<String> {
    let mut used: Vec<String> = Vec::new();
    for x in rows {
        let n = match col {
            Col::Coating => x.coating.trim(),
            Col::Material => x.material.trim(),
            _ => continue,
        };
        if !n.is_empty() && !used.iter().any(|u| u.eq_ignore_ascii_case(n)) {
            used.push(n.to_string());
        }
    }
    used
}

/// 一覧を出さずに決める字: 打った字 text で絞った一覧の最初の候補か（[`takes_choice`]）、打った字
pub fn settle(col: Col, names: &[GlassChoice], rows: &[Row], text: String) -> String {
    if !col.has_list() {
        return text;
    }
    let first = (list_choices(col, names, &used_names(rows, col), &text, true).into_iter()).next();
    first
        .map(|x| x.0)
        .filter(|x| takes_choice(col, x, &text))
        .unwrap_or(text)
}

/// 入力できるドロップダウンの候補（値、説明）。種類は面タイプ、ガラスはガラスカタログ（と鏡）、膜は系で使える膜
/// （names にガラス・膜の候補）。filter なら text で絞る（完全一致を先に、次に前方一致、部分一致）
pub fn list_choices(
    col: Col,
    names: &[GlassChoice],
    used: &[String],
    text: &str,
    filter: bool,
) -> Vec<(String, String)> {
    let narrow = |all: Vec<(String, String)>| if filter { by_name(&all, text) } else { all };
    // この系で使っている名前のうち、候補に無いもの
    let extra = |skip: &dyn Fn(&str) -> bool| -> Vec<(String, String)> {
        used.iter()
            .filter(|u| !skip(u))
            .filter(|u| !names.iter().any(|g| g.name.eq_ignore_ascii_case(u)))
            .map(|u| (u.clone(), tr("used in this system").to_string()))
            .collect()
    };
    match col {
        Col::Type => {
            let names: Vec<&str> = if filter {
                type_matches(text)
            } else {
                TYPE_NAMES.iter().map(|x| x.0).collect()
            };
            names
                .into_iter()
                .map(|t| {
                    let d = TYPE_NAMES.iter().find(|x| x.0 == t).map_or("", |x| tr(x.1));
                    (t.to_string(), d.to_string())
                })
                .collect()
        }
        Col::Material => {
            // この系で使っているガラス（カタログに無いものも）を先に、次に鏡、カタログ
            let all = extra(&|u| u.eq_ignore_ascii_case("MIRROR"))
                .into_iter()
                .chain(std::iter::once((
                    "MIRROR".to_string(),
                    tr("Mirror").to_string(),
                )))
                .chain(names.iter().map(|g| (g.name.clone(), g.desc.clone())))
                .collect();
            narrow(all)
        }
        Col::Coating => {
            // 系で使える膜（由来つき）を先に、次にこの系で使っているがほかに無い名前（膜のファイル・モデルの名前など）
            let all = names
                .iter()
                .map(|g| (g.name.clone(), g.desc.clone()))
                .chain(extra(&|_| false))
                .collect();
            narrow(all)
        }
        _ => Vec::new(),
    }
}

/// ガラスの欄の名前を受けるか: 空・AIR・MIRROR、カタログのガラス、モデルガラス nd,νd、medium なら屈折率（1 以上の数）。
/// カタログをまだ読んでいなければ受ける
pub fn glass_known(t: &str, glasses: &[GlassChoice], medium: bool) -> bool {
    material_ok(t, glasses, &[]).is_ok()
        || (medium && t.trim().parse::<f64>().is_ok_and(|n| n >= 1.0))
}

/// ガラスの欄の文字を入れられるか: 空・AIR・MIRROR、nd,νd[,ΔPgF] のモデルガラス、カタログのガラス、表で使っている
/// ガラス。カタログをまだ読んでいなければ serve に任せる
pub fn material_ok(text: &str, glasses: &[GlassChoice], rows: &[Row]) -> Result<(), String> {
    let m = text.trim();
    if m.is_empty()
        || m.eq_ignore_ascii_case("AIR")
        || m.eq_ignore_ascii_case("MIRROR")
        || glasses.is_empty()
        || glasses.iter().any(|g| g.name.eq_ignore_ascii_case(m))
        || rows.iter().any(|r| r.material.eq_ignore_ascii_case(m))
    {
        return Ok(());
    }
    let v: Vec<f64> = m
        .split(',')
        .filter_map(|x| x.trim().parse::<f64>().ok())
        .collect();
    if (2..=3).contains(&v.len()) && m.split(',').count() == v.len() && v[0] > 0.0 {
        return Ok(());
    }
    Err(trf(
        "Glass {} is not in the catalogs (write a model glass as nd,νd like 1.5,60; add catalogs in File > Catalog folders…)",
        &[&m],
    ))
}
