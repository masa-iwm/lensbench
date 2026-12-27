//! 近い実在のガラス: ガラスの一覧を、直接指定した nd・νd・ΔPgF に近い順の候補にする（[`Near`]）。並べ方はガラスの置き換えと同じ近さで、
//! 替えただけのときの評価関数の値は解析 `glass-near` に頼む。モデルガラスを全部まとめて替える一覧（[`Swaps`]）も同じ解析から

use std::collections::HashMap;

use lensbench_core::glass::base_name;
use lensbench_core::text::fmt_num;
use lensbench_design::glass_near::{NearGlass, NearOut};
use lensbench_design::glass_sub::Closeness;
use lensbench_gui_base::i18n::{n_, tr, trf};
use serde_json::{json, Map, Value};

use super::rows::GlassRow;
use crate::lens_data::{mat_nums, mat_short, MatKind, Row};

/// 一覧に並べる候補の数
const SHOWN: usize = 30;

/// 候補の値を頼んだときの条件（変われば頼み直す）
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    surface: usize,
    catalog: String,
    /// 系の版
    rev: u64,
    /// 評価関数の設定
    merit: Option<Value>,
}

/// ガラスの一覧を近い順にする的と、候補ごとの値
#[derive(Debug, Clone, PartialEq)]
pub struct Near {
    nums: [f64; 3],
    asked: Option<Asked>,
    /// 頼んだ答えを待っているか
    waits: bool,
    /// 名前とカタログ（大文字）ごとの値
    vals: HashMap<(String, String), NearGlass>,
    /// 答えを受け取った回数（並べ直す目安）
    answers: u32,
    merit0: Option<f64>,
    notes: Vec<String>,
}

fn key(name: &str, catalog: &str) -> (String, String) {
    (base_name(name).to_uppercase(), catalog.to_uppercase())
}

impl Near {
    /// 材料の欄の字 text（直接指定のものだけ）から
    pub fn of(text: &str) -> Option<Near> {
        Some(Near {
            nums: mat_nums(text)?,
            asked: None,
            waits: false,
            vals: HashMap::new(),
            answers: 0,
            merit0: None,
            notes: Vec::new(),
        })
    }

    /// 的の nd・νd・ΔPgF（屈折率だけなら νd は 0）
    pub fn nums(&self) -> [f64; 3] {
        self.nums
    }

    /// 並び（[`Self::sort`]）が変わる元: 的と、受け取った答え
    pub(super) fn order(&self) -> ([f64; 3], u32) {
        (self.nums, self.answers)
    }

    /// 解析の答えのうち、ガラス g の値
    fn val(&self, g: &GlassRow) -> Option<&NearGlass> {
        self.vals.get(&key(&g.name, &g.catalog))
    }

    /// ガラスマップの上の的の場所 (νd, nd)（屈折率だけなら無し）
    pub fn at(&self) -> Option<(f64, f64)> {
        (self.nums[1] != 0.0).then_some((self.nums[1], self.nums[0]))
    }

    /// 欄の字が変わったら、的も変える（カタログのガラスになったら前の的のまま、選び比べられるように）
    pub fn follow(&mut self, text: &str) {
        if let Some(n) = Near::of(text).filter(|n| n.nums != self.nums) {
            *self = n;
        }
    }

    /// ガラスの近さ（ガラスの置き換えと同じ。屈折率だけなら nd だけで比べる）。解析の答えがあれば、まとめて替える一覧
    /// （[`Swaps`]）と同じく、系の温度・気圧での値と、モデルガラスの式から求めた値の近さ
    fn far(&self, g: &GlassRow) -> f64 {
        if let Some(x) = self.val(g) {
            return x.distance * x.distance;
        }
        let [nd, vd, dpgf] = self.nums;
        let vd = if vd == 0.0 { f64::INFINITY } else { vd };
        Closeness::default().distance2((g.nd, g.vd, g.dpgf), (nd, vd, dpgf))
    }

    /// 一覧の行 idx から、近い順の候補
    pub(super) fn sort(&self, rows: &[GlassRow], mut idx: Vec<usize>) -> Vec<usize> {
        idx.retain(|&i| self.far(&rows[i]).is_finite());
        idx.sort_by(|&a, &b| self.far(&rows[a]).total_cmp(&self.far(&rows[b])));
        idx.truncate(SHOWN);
        idx
    }

    /// 的の字
    pub fn title(&self) -> String {
        let [nd, vd, _] = self.nums;
        let t = match vd == 0.0 {
            true => fmt_num(nd),
            false => mat_short(&format!("{nd},{vd}")),
        };
        trf("Closest to {}", &[&t])
    }

    /// 候補の値を頼む解析 `glass-near` の設定。系の版 rev・カタログの絞り込み・評価関数の設定が前と同じなら None。text は欄の今の字
    /// （カタログのガラスに替えた後は、前の答えのまま見せる）
    pub fn ask(
        &mut self,
        text: &str,
        surface: Option<usize>,
        (catalog, rev): (&str, u64),
        merit: Option<&Value>,
    ) -> Option<Value> {
        let now = Asked {
            surface: surface?,
            catalog: catalog.to_string(),
            rev,
            merit: merit.cloned(),
        };
        // 答えを待っている間でも、系が変わったら頼み直す（前の答えは捨てられることがある）
        if mat_nums(text) != Some(self.nums) || self.asked.as_ref() == Some(&now) {
            return None;
        }
        // 系の温度・気圧で比べる計算の側と順が少し違っても足りるように、多めに
        let mut p = json!({
            "cmd": "glass-near", "surfaces": [now.surface], "catalogs": now.catalog,
            "count": SHOWN + 10,
        });
        if let Some(m) = merit {
            p["merit"] = m.clone();
        }
        self.asked = Some(now);
        self.waits = true;
        Some(p)
    }

    /// 頼んだ答え（誤りは文）。前の的への答えは捨てる
    pub fn took(&mut self, v: Result<&Value, &str>) {
        let out = v.map_err(str::to_string).and_then(read);
        let of = |o: &NearOut| o.surfaces.first().and_then(|s| mat_nums(&s.material));
        if out.as_ref().is_ok_and(|o| of(o) != Some(self.nums)) {
            return;
        }
        self.waits = false;
        self.answers += 1;
        self.vals.clear();
        self.merit0 = None;
        self.notes.clear();
        match out {
            Ok(o) => {
                self.merit0 = o.merit0;
                self.notes = o.notes;
                let all = o.surfaces.into_iter().flat_map(|s| s.glasses);
                self.vals = all.map(|g| (key(&g.glass, &g.catalog), g)).collect();
            }
            Err(e) => self.notes.push(e),
        }
    }

    /// 的の横に出す字: 今の値・待っている・注意
    pub fn state(&self) -> String {
        let mut v = Vec::new();
        if self.waits {
            v.push(tr("Computing…").to_string());
        }
        if let Some(m) = self.merit0 {
            v.push(trf("Merit now {}", &[&merit_text(m)]));
        }
        v.extend(self.notes.iter().map(|n| lensbench_core::i18n::tr(n)));
        v.join("  ")
    }

    /// 候補の行の字: nd の差・νd の差・替えただけの評価関数の値（範囲の外なら ⚠）
    pub fn cells(&self, g: &GlassRow) -> [String; 3] {
        let [nd, vd, _] = self.nums;
        let of = self.val(g);
        let merit = match of {
            Some(x) if !x.in_range => "⚠".to_string(),
            Some(x) => x.merit.map(merit_text).unwrap_or_else(|| "—".into()),
            None => String::new(),
        };
        // 答えが届くまでは、欄の数とカタログの値の差
        let (dnd, dvd) = match of {
            Some(x) => (x.dnd, x.dvd),
            None => (g.nd - nd, (vd != 0.0).then_some(g.vd - vd)),
        };
        let [dnd, dvd] = diffs(dnd, dvd);
        [dnd, dvd, merit]
    }

    /// 候補の行の説明: ΔPgF の差・相対価格・状態・範囲
    pub fn detail(&self, g: &GlassRow) -> String {
        let x = self.val(g);
        let d = x.map_or(g.dpgf - self.nums[2], |x| x.ddpgf);
        let mut v = vec![format!("ΔPgF {d:+.4}")];
        if let Some(x) = x {
            v.extend(x.cost.map(|c| trf("Relative cost {}", &[&fmt_num(c)])));
            v.extend((x.status.as_deref()).map(|s| trf("Status: {}", &[&status_text(s)])));
            if !x.in_range {
                v.push(tr(OUT_OF_RANGE).to_string());
            }
        }
        v.join("\n")
    }
}

/// nd の差・νd の差の字（2 つの一覧で同じ形）
fn diffs(dnd: f64, dvd: Option<f64>) -> [String; 2] {
    let dvd = dvd.map(|x| format!("{x:+.2}")).unwrap_or_default();
    [format!("{dnd:+.5}"), dvd]
}

const OUT_OF_RANGE: &str =
    n_("The system's wavelengths are outside the range of the dispersion formula");

/// 近い順の一覧の列の名前（nd の差・νd の差・評価関数）と、評価関数の列の説明
pub fn near_heads() -> [&'static str; 3] {
    ["Δnd", "Δνd", tr("Merit")]
}

pub fn near_merit_hint() -> &'static str {
    tr("Merit function (the optimization settings; RMS spot radius [mm] by default) with only this glass changed. Nothing is optimized")
}

fn merit_text(x: f64) -> String {
    format!("{x:.4e}")
        .parse::<f64>()
        .map_or_else(|_| String::new(), fmt_num)
}

/// カタログの状態の名前
fn status_text(s: &str) -> &str {
    let t = match s {
        "standard" => n_("Standard"),
        "preferred" => n_("Preferred"),
        "obsolete" => n_("Obsolete"),
        "special" => n_("Special"),
        "melt" => n_("Melt"),
        s => return s,
    };
    tr(t)
}

fn read(v: &Value) -> Result<NearOut, String> {
    serde_json::from_value(v.clone()).map_err(|e| e.to_string())
}

/// 最適化の設定 p（serve の optimize の params）のうち、評価関数だけ
pub fn merit_params(p: &Value) -> Value {
    const KEYS: [&str; 5] = [
        "merit",
        "terms",
        "reference",
        "rings",
        "stopped_as_vignetted",
    ];
    let of = |k: &str| Some((k.to_string(), p.get(k)?.clone()));
    let m: Map<String, Value> = KEYS.into_iter().filter_map(of).collect();
    m.into()
}

/// 要素 owner（面の詳細なら face）の材料の欄の字 text の面
pub fn field_surface(rows: &[Row], owner: &str, face: Option<usize>, text: &str) -> Option<usize> {
    if face.is_some() {
        return face.filter(|&j| j < rows.len());
    }
    let nums = mat_nums(text)?;
    rows.iter().position(|r| {
        let id = r.name.as_deref().and_then(|n| n.split(':').next());
        id == Some(owner) && mat_nums(&r.material) == Some(nums)
    })
}

/// モデルガラスの面の数
pub fn model_count(rows: &[Row]) -> usize {
    let model = |r: &&Row| MatKind::of(&r.material) == MatKind::Model;
    rows.iter().filter(model).count()
}

/// まとめて替える 1 つの面
#[derive(Debug, Clone, PartialEq)]
pub struct Swap {
    pub surface: usize,
    /// 今の値と、替えるガラス（面に書く名前）
    pub from: String,
    pub to: String,
    pub dnd: f64,
    pub dvd: Option<f64>,
}

impl Swap {
    /// 一覧の行の字: 面・今の値・ガラス・nd の差・νd の差
    pub fn cells(&self) -> [String; 5] {
        let [dnd, dvd] = diffs(self.dnd, self.dvd);
        let surface = self.surface.to_string();
        [surface, self.from.clone(), self.to.clone(), dnd, dvd]
    }
}

/// モデルガラスをそれぞれ一番近いガラスに替える一覧
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Swaps {
    pub rows: Vec<Swap>,
    /// 評価関数の値の行（今 → 替えた後）と注意
    pub notes: Vec<String>,
}

impl Swaps {
    /// 列の名前（[`Swap::cells`]）
    pub fn heads() -> [&'static str; 5] {
        [tr("Surface"), tr("Now"), tr("Glass"), "Δnd", "Δνd"]
    }

    /// 頼む解析の設定
    pub fn ask(merit: Option<&Value>) -> Value {
        let mut p = json!({ "cmd": "glass-near", "count": 8 });
        if let Some(m) = merit {
            p["merit"] = m.clone();
        }
        p
    }

    /// 解析の答えから
    pub fn of(v: &Value) -> Result<Swaps, String> {
        let o = read(v)?;
        let mut rows = Vec::new();
        let mut notes = Vec::new();
        let best = |g: &[NearGlass]| g.iter().find(|x| x.in_range).cloned();
        for s in &o.surfaces {
            match best(&s.glasses) {
                Some(g) => rows.push(Swap {
                    surface: s.surface,
                    from: mat_short(&s.material),
                    to: g.glass,
                    dnd: g.dnd,
                    dvd: g.dvd,
                }),
                None => notes.push(trf(
                    "Surface {}: no glass covers the system's wavelengths",
                    &[&s.surface],
                )),
            }
        }
        // 面が 1 つなら、その候補の値
        let one = || best(&o.surfaces.first()?.glasses)?.merit;
        let after = if o.surfaces.len() > 1 {
            o.merit_all
        } else {
            one()
        };
        if let (Some(a), Some(b)) = (o.merit0, after) {
            let (a, b) = (merit_text(a), merit_text(b));
            notes.insert(0, trf("Merit function: {} now, {} after", &[&a, &b]));
        }
        notes.extend(o.notes.iter().map(|n| lensbench_core::i18n::tr(n)));
        Ok(Swaps { rows, notes })
    }
}
