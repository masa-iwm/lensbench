//! 種類・ガラス・膜の列の候補と、ガラスの欄に入れられる字

use std::collections::HashMap;

use lensbench_core::glass::qualified;
use lensbench_design::glass_sub::Closeness;
use lensbench_gui_base::choices::{by_name, Named};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::num::half_width;
use serde_json::Value;

use super::{type_matches, type_off, Col, MatPlace, Row, TYPE_NAMES};

/// ガラスの候補（GUI のガラスカタログの名前と、カタログ・nd・νd の説明）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlassChoice {
    /// 欄に入れる字
    pub name: String,
    pub desc: String,
    /// ガラスのカタログの名前（膜などガラスでない候補は空）
    pub catalog: String,
    /// nd・νd・ΔPgF（分からない数は NaN、ガラスでない候補は 0）
    pub nums: [f64; 3],
}

impl GlassChoice {
    /// カタログの中の名前（`名前@カタログ` の前）
    fn base(&self) -> &str {
        match self.name.rsplit_once('@') {
            Some((n, c)) if c.eq_ignore_ascii_case(&self.catalog) => n,
            _ => &self.name,
        }
    }

    /// カタログを付けた名前
    fn full(&self) -> String {
        qualified(self.base(), &self.catalog)
    }
}

/// 一覧に出す理想の反射防止コーティング（名前 `I.透過率` と、反射 [%]）
const IDEAL_AR: [(&str, f64); 3] = [("I.995", 0.5), ("I.99", 1.0), ("I.999", 0.1)];

/// 計算の返事 v（`coatings`）の使える膜（`available`）を、膜の欄の候補にする。先頭に、膜のファイルが無くても使える理想の
/// 反射防止を置く
pub fn coat_choices(v: &Value) -> Vec<GlassChoice> {
    let ideal = IDEAL_AR.iter().map(|(name, r)| {
        let desc = trf("ideal AR coating, {} % reflection per surface", &[r]);
        (name.to_string(), desc)
    });
    let own = v["available"].as_array().into_iter().flatten();
    let own = own.filter_map(|c| {
        let desc = match c["origin"].as_str().unwrap_or_default() {
            "system" => tr("system settings"),
            "store" => tr("shared store"),
            o => o,
        };
        Some((c["coat"].as_str()?.to_string(), desc.to_string()))
    });
    (ideal.chain(own))
        .map(|(name, desc)| GlassChoice {
            name,
            desc,
            ..Default::default()
        })
        .collect()
}

/// フォルダの全部のガラス all（名前はカタログの中の名前）を、ガラスカタログが catalogs の文書の欄に入れる候補にする。
/// 名前だけのガラスは文書のカタログから順に引くので、名前だけでは引けない物は `名前@カタログ` にする
pub fn doc_glasses(all: &[GlassChoice], catalogs: &[String]) -> Vec<GlassChoice> {
    let order = |g: &GlassChoice| {
        let mut c = catalogs.iter();
        c.position(|c| c.eq_ignore_ascii_case(&g.catalog))
    };
    // 名前だけで引けるガラスのカタログ
    let mut first: HashMap<&str, usize> = HashMap::new();
    for g in all {
        if let Some(k) = order(g) {
            let e = first.entry(&g.name).or_insert(k);
            *e = k.min(*e);
        }
    }
    all.iter()
        .map(|g| {
            let plain = order(g).is_some_and(|k| first.get(g.name.as_str()) == Some(&k));
            let mut g = g.clone();
            if !plain && !g.catalog.is_empty() {
                g.name = g.full();
            }
            g
        })
        .collect()
}

/// 名前 name だけでは引けず、カタログを付ければ引ける候補
fn outside<'a>(name: &str, glasses: &'a [GlassChoice]) -> Vec<&'a GlassChoice> {
    if glasses.iter().any(|g| g.name.eq_ignore_ascii_case(name)) {
        return Vec::new();
    }
    let same = |g: &&GlassChoice| g.base().eq_ignore_ascii_case(name);
    glasses.iter().filter(same).collect()
}

/// ガラスの欄の字 name のガラスを、カタログを付けた名前で（候補に無ければ字のまま）。欄の字と一覧のガラスを比べるときに使う
pub fn full_name(name: &str, glasses: &[GlassChoice]) -> String {
    let n = name.trim();
    let hit = glasses.iter().find(|g| g.name.eq_ignore_ascii_case(n));
    hit.map_or_else(|| n.to_string(), GlassChoice::full)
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

/// 入力できるドロップダウンの候補（値、説明）。種類は替えられる面タイプ（[`type_off`]）、ガラスはガラスカタログ（と鏡）、膜は系で使える膜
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
            // カタログを付けた名前が 1 つだけなら、同じガラスを 2 行にしない
            .filter(|u| col != Col::Material || outside(u, names).len() != 1)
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
                .filter(|t| type_off(t).is_none())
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

/// nd・νd・ΔPgF が nums に一番近い候補（νd が 0 なら nd だけで。近さはガラスの置き換えと同じ [`Closeness`]）。文書の
/// ガラスカタログにあるガラス（名前だけで引けるもの）を先に見る
pub(super) fn nearest_choice(nums: [f64; 3], glasses: &[GlassChoice]) -> Option<&GlassChoice> {
    let near = Closeness::default();
    let far = |g: &GlassChoice| {
        let [nd, vd, dpgf] = g.nums;
        let vd = if nums[1] == 0.0 { 0.0 } else { vd };
        near.distance2((nd, vd, dpgf), nums.into())
    };
    let best = |plain: bool| {
        let all = glasses.iter().filter(|g| !g.name.contains('@') == plain);
        let all = all.filter(|g| !g.catalog.is_empty() && far(g).is_finite());
        all.min_by(|a, b| far(a).total_cmp(&far(b)))
    };
    best(true).or_else(|| best(false))
}

/// 材料の候補 n 個の一覧の下に出す字: 絞り方と、直接指定の書き方
pub fn glass_footer(n: usize) -> String {
    format!(
        "{}\n{}",
        trf("{} items. Type to filter (name, catalog, nd)", &[&n]),
        tr("To enter the index directly, type nd,νd such as 1.5,60")
    )
}

/// 書ける屈折率の上限（赤外の材料でも 4 ほど）
pub(super) const MAX_INDEX: f64 = 10.0;

/// 所 place のガラスの欄の字を受けるか、受けない理由。受けるのはカタログのガラスとモデルガラス nd,νd。空（空気）は、
/// 空気を選べる所（面・媒質の欄）だけ。媒質の欄は屈折率（1〜10 の数）も。カタログをまだ読んでいなければ、名前は受ける
pub fn glass_check(t: &str, glasses: &[GlassChoice], place: MatPlace) -> Result<(), String> {
    let t = half_width(t);
    let t = t.trim();
    let medium = place == MatPlace::Medium;
    if t.is_empty() && place == MatPlace::Glass {
        return Err(tr("Enter a glass name, or a model glass as nd,νd like 1.5,60").to_string());
    }
    if let Ok(n) = t.parse::<f64>() {
        return match medium {
            true if (1.0..=MAX_INDEX).contains(&n) => Ok(()),
            true => Err(trf(
                "{} is not a refractive index (write 1 to 10, a glass name, or a model glass as nd,νd like 1.5,60)",
                &[&t],
            )),
            false => Err(trf(
                "{} is not a glass name (write a model glass as nd,νd like 1.5,60)",
                &[&t],
            )),
        };
    }
    glass_name(t, glasses, &[]).map(|_| ())
}

/// ガラスの欄に打った字を、文書に入れる名前にする: 空・AIR・MIRROR、nd,νd[,ΔPgF] のモデルガラス、表で使っているガラスは
/// そのまま。カタログのガラスは候補（[`doc_glasses`]）の名前に（文書のガラスカタログに無いガラスは `名前@カタログ`。同じ名前が
/// 複数のカタログにあれば一覧の先のもの）。全角で打った字は半角にする。カタログをまだ読んでいなければ serve に任せる。無いガラスは断る理由
pub fn glass_name(text: &str, glasses: &[GlassChoice], rows: &[Row]) -> Result<String, String> {
    let text = half_width(text);
    let m = text.trim();
    let as_is = Ok(m.to_string());
    if m.is_empty()
        || m.eq_ignore_ascii_case("AIR")
        || m.eq_ignore_ascii_case("MIRROR")
        || glasses.is_empty()
    {
        return as_is;
    }
    // カタログを付けて打ったガラスも、名前だけで引けるなら名前だけに
    let same = |g: &&GlassChoice| {
        g.name.eq_ignore_ascii_case(m) || m.contains('@') && g.full().eq_ignore_ascii_case(m)
    };
    if let Some(g) = glasses.iter().find(same) {
        return Ok(g.name.clone());
    }
    let used = rows.iter().any(|r| r.material.eq_ignore_ascii_case(m));
    match outside(m, glasses)[..] {
        // 表で使っているガラスと同じ名前が複数のカタログにあれば、どれか決められないので、表と同じ名前のまま
        [_, _, ..] if used => return as_is,
        [g, ..] => return Ok(g.name.clone()),
        [] if used => return as_is,
        [] => {}
    }
    let v: Vec<f64> = m
        .split(',')
        .filter_map(|x| x.trim().parse::<f64>().ok())
        .collect();
    if (2..=3).contains(&v.len())
        && m.split(',').count() == v.len()
        && v[0] > 1.0
        && v[0] <= MAX_INDEX
    {
        return as_is;
    }
    Err(trf(
        "Glass {} is not in the catalogs (write a model glass as nd,νd like 1.5,60; add catalogs in File > Catalog folders…)",
        &[&m],
    ))
}
