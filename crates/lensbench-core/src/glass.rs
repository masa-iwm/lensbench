//! ガラスカタログ（AGF 形式）と屈折率。
//!
//! 分散式 1〜13、カタログ温度での空気に対する相対屈折率、系の温度・気圧への換算（カタログの dn/dT と
//! 空気の屈折率による）。OpticStudio の INDX と 1e-15 で一致する。

use crate::jet::Re;
use crate::{LockExt, RwLockExt};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct Glass {
    pub name: String,
    pub catalog: String,
    /// 分散式の番号（AGF の 1〜13。0 は利用者の材料で、屈折率は拡張の表のカタログ `catalog` のモデル `name` が
    /// 返す（係数 `c` は空。[`crate::usermaterial`]）。その拡張の無いプロセスでは屈折率を求められない）
    pub formula: i32,
    pub c: Vec<f64>,
    /// D0 D1 D2 E0 E1 λtk Tref
    pub td: [f64; 7],
    pub ld: Option<[f64; 2]>,
    /// 波長 [µm]、内部透過率、厚さ [mm]
    pub it: Vec<[f64; 3]>,
    /// カタログの性質（AGF の ED・OD の行）。無ければ None
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<GlassProps>,
    /// カタログの状態（AGF の NM の 8 番目: 0 標準・1 推奨・2 廃止・3 特殊・4 溶解）。書いていなければ None
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u8>,
    /// ガラスの置き換えの候補にしない（AGF の NM の 7 番目、OpticStudio の Exclude Substitution）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_substitute: bool,
}

/// カタログのガラスの性質（AGF の ED の行の熱膨張係数・比重・ΔPgF、OD の行の相対価格と耐性の等級）
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub struct GlassProps {
    /// 熱膨張係数 −30〜70 °C [10⁻⁶/K]（ED の 1 番目）
    pub tce: f64,
    /// 比重 [g/cm³]（ED の 3 番目）
    pub density: f64,
    /// 部分分散比の偏差 ΔPgF（ED の 4 番目）
    pub dpgf: f64,
    /// 相対価格（OD の 1 番目。書いていなければ 0、カタログに値が無ければ負（-1））
    pub cost: f64,
    /// 耐性の等級（OD の 2〜6 番目: 耐候性 CR・耐汚染性 FR・耐酸性 SR・耐アルカリ性 AR・耐リン酸塩性 PR）。
    /// 書いていない・値が無い（負）なら None
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resist: Option<[Option<f64>; 5]>,
}

impl GlassProps {
    /// 相対価格（カタログに値が無ければ None）
    pub fn cost(&self) -> Option<f64> {
        (self.cost > 0.0).then_some(self.cost)
    }
}

impl Glass {
    /// カタログ温度での相対屈折率（分散式）。利用者の材料（[`crate::usermaterial`]）はモデルの基準温度・1 atm で
    pub fn n_cat(&self, l: f64) -> f64 {
        self.n_cat_g(l)
    }

    /// [`Glass::n_cat`] を数の型 T で（[`Jet3`] なら波長の微分も。式は 1 つ）
    pub fn n_cat_g<T: Re>(&self, l: T) -> T {
        if self.formula == crate::usermaterial::USER_FORMULA {
            return l.map_num(&|x| crate::usermaterial::index(self, x, self.td[6], 1.0));
        }
        // 式が使う係数は 10 個まで（11 の c[9]）。屈折率の評価ごとにヒープを確保しないよう配列に写す。足りない係数は
        // NaN（手で組んだ Glass だけ。追跡は NaN の屈折率を不正として止める）
        let c: [T; 10] = std::array::from_fn(|i| T::k(self.c.get(i).copied().unwrap_or(f64::NAN)));
        let one = T::k(1.0);
        let l2 = l * l;
        match self.formula {
            1 => (c[0]
                + c[1] * l2
                + c[2] / l2
                + c[3] / l2.powi(2)
                + c[4] / l2.powi(3)
                + c[5] / l2.powi(4))
            .sqrt(),
            2 => {
                (one + c[0] * l2 / (l2 - c[1]) + c[2] * l2 / (l2 - c[3]) + c[4] * l2 / (l2 - c[5]))
                    .sqrt()
            }
            3 => {
                let lh = one / (l2 - T::k(0.028));
                c[0] + c[1] * lh + c[2] * lh * lh + c[3] * l2 + c[4] * l2 * l2 + c[5] * l2.powi(3)
            }
            4 => (one + c[0] + c[1] * l2 / (l2 - c[2] * c[2]) + c[3] / (l2 - c[4] * c[4])).sqrt(),
            5 => c[0] + c[1] / l + c[2] / l.powf(3.5),
            6 => (one + sum((0..4).map(|i| c[2 * i] * l2 / (l2 - c[2 * i + 1])))).sqrt(),
            7 => (c[0] + c[1] / (l2 - c[2]) - c[3] * l2).sqrt(),
            8 => (c[0] + c[1] * l2 / (l2 - c[2]) - c[3] * l2).sqrt(),
            9 => (c[0] + c[1] * l2 / (l2 - c[2]) + c[3] * l2 / (l2 - c[4])).sqrt(),
            10 => (c[0] + c[1] * l2 + sum((2..8).map(|k| c[k] / l2.powi(k as i32 - 1)))).sqrt(),
            11 => (one + sum((0..5).map(|i| c[2 * i] * l2 / (l2 - c[2 * i + 1])))).sqrt(),
            12 => (c[0]
                + c[1] * l2
                + c[2] / l2
                + c[3] / l2.powi(2)
                + c[4] / l2.powi(3)
                + c[5] / l2.powi(4)
                + c[6] * l2 * l2
                + c[7] * l2.powi(3))
            .sqrt(),
            13 => (c[0]
                + c[1] * l2
                + c[2] * l2 * l2
                + sum((3..9).map(|k| c[k] / l2.powi(k as i32 - 2))))
            .sqrt(),
            // 読込（parse_agf）で 1〜13 以外は止めているので、ここへは手で組んだ Glass だけが来る。panic せず NaN にする
            // （追跡は NaN の屈折率を不正として止める）
            _ => T::k(f64::NAN),
        }
    }

    /// 系の温度 t [℃]・気圧 p [atm] での相対屈折率（系の空気 = 1）。
    pub fn n(&self, wl: f64, t: f64, p: f64) -> f64 {
        self.n_g(wl, t, p)
    }

    /// [`Glass::n`] を数の型 T で
    pub fn n_g<T: Re>(&self, wl: T, t: f64, p: f64) -> T {
        // 利用者の材料は空気・温度の換算もモデルが受け持つ
        if self.formula == crate::usermaterial::USER_FORMULA {
            return wl.map_num(&|x| crate::usermaterial::index(self, x, t, p));
        }
        let [d0, d1, d2, e0, e1, ltk, tref] = self.td;
        if t == tref && p == 1.0 {
            return self.n_cat_g(wl);
        }
        let a_sys = air(wl, t, p);
        let a_ref = air(wl, tref, 1.0);
        let lc = wl * a_sys / a_ref;
        let nr = self.n_cat_g(lc);
        let dt = t - tref;
        let k = T::k;
        let dn = (nr * nr - k(1.0)) / (k(2.0) * nr)
            * (k(d0 * dt + d1 * dt * dt + d2 * dt.powi(3))
                + k(e0 * dt + e1 * dt * dt) / (lc * lc - k(ltk.signum() * ltk * ltk)));
        (nr * a_ref + dn) / a_sys
    }

    /// 系の中での屈折率（「Adjust Index Data To Environment」がオフならカタログの値のまま）。
    pub fn index(&self, wl: f64, t: f64, p: f64, adjust: bool) -> f64 {
        self.index_g(wl, t, p, adjust)
    }

    /// [`Glass::index`] を数の型 T で
    pub fn index_g<T: Re>(&self, wl: T, t: f64, p: f64, adjust: bool) -> T {
        if adjust {
            self.n_g(wl, t, p)
        } else {
            self.n_g(wl, self.td[6], 1.0)
        }
    }
}

/// 和（f64 の `sum` と同じ順に左から足す）
fn sum<T: Re>(it: impl Iterator<Item = T>) -> T {
    it.fold(T::k(-0.0), |a, b| a + b)
}

/// d 線・F 線・C 線の波長 [µm]（アッベ数 vd = (nd − 1)/(nF − nC)）
pub const WL_D: f64 = 0.587_561_8;
pub const WL_F: f64 = 0.486_132_7;
pub const WL_C: f64 = 0.656_272_5;

/// OpticStudio のモデルガラス（nd・vd・ΔPgF）の屈折率（λ [µm]）。
///
/// Conrady の形 n = A + B/λ + C/λ^3.5 で、係数は nd − 1、(nd − 1)/vd、ΔPgF (nd − 1)/vd の一次式。
/// OpticStudio 2026 R1.01 の INDX（128 組 × 24 波長、0.35〜2.3 µm）から決め、すべて 1e-15 以内で一致する
///。この波長範囲の外は外挿（未照合）。d 線での値は nd とわずかに違う（OpticStudio も同じ）。
pub fn model_index(nd: f64, vd: f64, dpgf: f64, wl: f64) -> f64 {
    model_index_g(nd, vd, dpgf, wl)
}

/// [`model_index`] を数の型 T で
pub fn model_index_g<T: Re>(nd: f64, vd: f64, dpgf: f64, wl: T) -> T {
    let k = T::k;
    // νd が 0 なら分散なし（材料の字 `nd,0` と同じ）
    if vd == 0.0 {
        return k(nd);
    }
    let [tg, td, tp] = model_terms(wl);
    let g = nd - 1.0;
    let d = g / vd;
    k(1.0) + k(g) * tg + k(d) * td + k(dpgf * d) * tp
}

/// [`model_index`] の nd・vd・dpgf での微分
pub fn model_index_grad(nd: f64, vd: f64, dpgf: f64, wl: f64) -> [f64; 3] {
    if vd == 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let [g, d, p] = model_terms(wl);
    let q = (nd - 1.0) / vd;
    [g + (d + dpgf * p) / vd, -q / vd * (d + dpgf * p), q * p]
}

/// モデルガラスの式の、nd − 1・(nd − 1)/vd・dpgf (nd − 1)/vd に掛ける値
fn model_terms<T: Re>(wl: T) -> [T; 3] {
    let k = T::k;
    let (a, b) = (k(1.0) / wl, wl.powf(-3.5));
    [
        k(0.985_115_460_58) + k(0.011_634_007_14) * a - k(7.643_260_3e-4) * b,
        k(-1.431_304_222) + k(0.499_823_474) * a + k(0.090_308_377) * b,
        k(8.849_31) - k(6.916_77) * a + k(0.454_415) * b,
    ]
}

/// 空気の屈折率（15℃基準、温度・気圧で換算）。
pub fn air<T: Re>(wl: T, t: f64, p: f64) -> T {
    let k = T::k;
    let l2 = wl * wl;
    let n15 = k(1.0)
        + (k(6432.8)
            + k(2949810.0) * l2 / (k(146.0) * l2 - k(1.0))
            + k(25540.0) * l2 / (k(41.0) * l2 - k(1.0)))
            * k(1e-8);
    k(1.0) + (n15 - k(1.0)) * k(p) / k(1.0 + 3.4785e-3 * (t - 15.0))
}

/// テキストファイルを読む（文字コードは [`decode_text`]）。
pub fn read_text(path: &Path) -> std::io::Result<String> {
    let raw = crate::vfs::read(path)?;
    Ok(decode_text(&raw))
}

/// 読んだテキストの文字コード
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[doc(hidden)]
pub enum TextEncoding {
    /// UTF-16（BOM で LE・BE を判定。OpticStudio の .zmx）
    Utf16,
    /// UTF-8（BOM の有無を問わない）。ASCII だけのファイルもこれ
    Utf8,
    /// Shift_JIS（日本語の Windows の ANSI、CP932）
    ShiftJis,
    /// Windows-1252（欧文の Windows の ANSI。Latin-1 の上位）
    Windows1252,
}

/// バイト列をテキストにする: BOM（UTF-16 LE/BE・UTF-8）→ BOM なしで UTF-8 として正しければ UTF-8 → Shift_JIS として
/// 誤りなく読めれば Shift_JIS → Windows-1252。以前は BOM のないものを 1 バイト = 1 文字（Latin-1）で読み、UTF-8・
/// CP932 の日本語の面の名前が化けたまま UTF-16 で保存されていた
pub fn decode_text(raw: &[u8]) -> String {
    decode_text_enc(raw).0
}

/// [`decode_text`] と同じで、判定した文字コードも返す
#[doc(hidden)]
pub fn decode_text_enc(raw: &[u8]) -> (String, TextEncoding) {
    if raw.len() >= 2 && (raw[..2] == [0xff, 0xfe] || raw[..2] == [0xfe, 0xff]) {
        let le = raw[0] == 0xff;
        let u: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        return (String::from_utf16_lossy(&u), TextEncoding::Utf16);
    }
    let body = raw.strip_prefix(&[0xef, 0xbb, 0xbf][..]).unwrap_or(raw);
    if let Ok(s) = std::str::from_utf8(body) {
        return (s.to_string(), TextEncoding::Utf8);
    }
    let (s, had_errors) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(body);
    // Windows-1252 の ° µ ± などの 1 バイトは Shift_JIS では半角カナに読める。全角の文字が 1 つもなく半角カナだけなら
    // Windows-1252 とみる（日本語の .zmx の名前・コメントは全角を含む）
    let halfwidth_only = s.chars().any(|c| ('\u{ff61}'..='\u{ff9f}').contains(&c))
        && !s
            .chars()
            .any(|c| c as u32 >= 0x3000 && !('\u{ff61}'..='\u{ff9f}').contains(&c));
    if !had_errors && !halfwidth_only {
        return (s.into_owned(), TextEncoding::ShiftJis);
    }
    let (s, _) = encoding_rs::WINDOWS_1252.decode_without_bom_handling(body);
    (s.into_owned(), TextEncoding::Windows1252)
}

/// AGF を読む（名前 → ガラス）。
///
/// 読んだ結果はプロセスの中で使い回す（ファイルの更新時刻と大きさが同じなら読み直さない）。カタログの玉ごと・
/// 組合せを動かすたびの系の作り直しで、数 MB の AGF を毎回読むと 1 回に数十 ms かかるため
pub fn load_agf(path: &Path) -> std::io::Result<HashMap<String, Glass>> {
    Ok((*load_agf_shared(path)?).clone())
}

/// これまでに読んだ AGF のファイル（正規化したパス、読んだ順）。系ファイルに書くとき、系のガラスがどのカタログの
/// ファイルから来たかを探すのに使う（lensbench-project の sysfile）。読込の使い回しの表と違って空にしない
static LOADED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// これまでにこのプロセスで読んだ AGF のファイル（読んだ順）
pub fn loaded_files() -> Vec<PathBuf> {
    LOADED.lock_ok().clone()
}

/// [`load_agf`] と同じだが、使い回しの結果をそのまま共有して返す（写さない）
pub fn load_agf_shared(path: &Path) -> std::io::Result<Arc<HashMap<String, Glass>>> {
    load_agf_shared_stamped(path).map(|(g, _)| g)
}

pub(crate) fn load_agf_shared_stamped(
    path: &Path,
) -> std::io::Result<(Arc<HashMap<String, Glass>>, crate::vfs::PathStamp)> {
    type Cache = HashMap<PathBuf, (crate::vfs::PathStamp, Arc<HashMap<String, Glass>>)>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let key = crate::vfs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let cache = CACHE.get_or_init(Default::default);
    if let Some((st, g)) = cache.lock_ok().get(&key) {
        if st.matches() {
            let hit = (g.clone(), st.clone());
            crate::vfs::record_stamps(std::slice::from_ref(&hit.1));
            return Ok(hit);
        }
    }
    let (raw, ps) = crate::vfs::read_stamped(path)?;
    let txt = decode_text(&raw);
    let cat = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let g = Arc::new(
        parse_agf(&txt, &cat)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?,
    );
    {
        let mut l = LOADED.lock_ok();
        if !l.contains(&key) {
            l.push(key.clone());
        }
    }
    if ps.is_valid() {
        let mut c = cache.lock_ok();
        bound_cache(&mut c);
        c.insert(key, (ps.clone(), g.clone()));
    }
    Ok((g, ps))
}

/// 読込の使い回しの表の大きさの上限（長く動く serve・GUI でフォルダ・カタログの組を変え続けても
/// 増え続けない）。超えたら空にする（次から読み直すだけで、結果は変わらない）
const CACHE_MAX: usize = 64;

fn bound_cache<K, V>(c: &mut HashMap<K, V>) {
    if c.len() >= CACHE_MAX {
        c.clear();
    }
}

/// AGF の本文を読む。分散式の番号が 1〜13 でない・数として読めない欄はその場で誤りにする（以前は読込を通り、追跡で
/// panic していた）
pub fn parse_agf(txt: &str, cat: &str) -> crate::Result<HashMap<String, Glass>> {
    use crate::Error;
    let mut out = HashMap::new();
    let mut cur: Option<Glass> = None;
    let flush = |g: Option<Glass>, out: &mut HashMap<String, Glass>| {
        if let Some(g) = g {
            if !g.c.is_empty() {
                out.insert(g.name.clone(), g);
            }
        }
    };
    for (ln, line) in txt.lines().enumerate() {
        let t: Vec<&str> = line.split_whitespace().collect();
        if t.is_empty() {
            continue;
        }
        let at = |what: &str| format!("{cat}.AGF line {} ({what})", ln + 1);
        let f = |s: &str| -> crate::Result<f64> {
            // 欠けた値を "-" と書くカタログがある（0 とみなす）
            if s == "-" {
                return Ok(0.0);
            }
            s.parse::<f64>()
                .map_err(|_| Error::Invalid(format!("{}: value {s:?} is not a number", at(t[0]))))
        };
        let nums = |v: &[&str]| v.iter().map(|v| f(v)).collect::<crate::Result<Vec<f64>>>();
        match t[0] {
            "NM" if t.len() >= 3 => {
                flush(cur.take(), &mut out);
                let x = f(t[2])?;
                if x.fract() != 0.0 || !(1.0..=13.0).contains(&x) {
                    return Err(Error::NotImplemented(format!(
                        "{}: glass {} dispersion formula {} is not supported (1 to 13)",
                        at("NM"),
                        t[1],
                        t[2]
                    )));
                }
                cur = Some(Glass {
                    name: t[1].to_string(),
                    catalog: cat.to_string(),
                    formula: x as i32,
                    c: Vec::new(),
                    td: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 20.0],
                    ld: None,
                    it: Vec::new(),
                    props: None,
                    // 7・8 番目（ガラスの置き換えから除く・状態）。読めなければ書いていないものとする
                    no_substitute: t.get(6).and_then(|v| v.parse::<f64>().ok()) == Some(1.0),
                    status: t
                        .get(7)
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|x| x.fract() == 0.0 && (0.0..=4.0).contains(x))
                        .map(|x| x as u8),
                });
            }
            "CD" => {
                if let Some(g) = cur.as_mut() {
                    g.c = nums(&t[1..])?;
                    let need = n_coef(g.formula);
                    // 書いていない後ろの係数は 0（AGF は 10 個書くのが普通だが、短い行もある）
                    g.c.resize(g.c.len().max(need).max(10), 0.0);
                }
            }
            "TD" => {
                if let Some(g) = cur.as_mut() {
                    let mut v = nums(&t[1..])?;
                    v.resize(7, 0.0);
                    g.td.copy_from_slice(&v[..7]);
                }
            }
            "IT" if t.len() >= 4 => {
                if let Some(g) = cur.as_mut() {
                    g.it.push([f(t[1])?, f(t[2])?, f(t[3])?]);
                }
            }
            // 性質の行は屈折率に効かないので、読めない値（"_" など）は 0 にして止めない
            "ED" if t.len() >= 5 => {
                if let Some(g) = cur.as_mut() {
                    let p = g.props.get_or_insert_with(GlassProps::default);
                    (p.tce, p.density, p.dpgf) = (loose(t[1]), loose(t[3]), loose(t[4]));
                }
            }
            "OD" if t.len() >= 2 => {
                if let Some(g) = cur.as_mut() {
                    let p = g.props.get_or_insert_with(GlassProps::default);
                    p.cost = loose(t[1]);
                    let r = |k: usize| {
                        t.get(k)
                            .and_then(|v| v.parse::<f64>().ok())
                            .filter(|x| x.is_finite() && *x >= 0.0)
                    };
                    let v = [r(2), r(3), r(4), r(5), r(6)];
                    p.resist = v.iter().any(Option::is_some).then_some(v);
                }
            }
            "LD" if t.len() >= 3 => {
                if let Some(g) = cur.as_mut() {
                    g.ld = Some([f(t[1])?, f(t[2])?]);
                }
            }
            _ => {}
        }
    }
    flush(cur.take(), &mut out);
    Ok(out)
}

/// 性質の行の数（読めなければ 0）
fn loose(s: &str) -> f64 {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
}

/// 分散式ごとの係数の数
fn n_coef(formula: i32) -> usize {
    match formula {
        5 => 3,
        7 | 8 => 4,
        4 | 9 => 5,
        1..=3 => 6,
        6 | 10 | 12 => 8,
        13 => 9,
        11 => 10,
        _ => 0,
    }
}

pub mod builtin;

/// フォルダ `dirs` を順に見て、カタログ `name` の AGF（大文字小文字は問わない）を探す
pub fn find_agf(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let want = format!("{}.AGF", name.to_uppercase());
    dirs.iter().find_map(|d| {
        crate::vfs::read_dir(d).ok()?.into_iter().find(|e| {
            e.file_name()
                .map(|n| n.to_string_lossy().to_uppercase())
                .unwrap_or_default()
                == want
        })
    })
}

/// 引いたガラスカタログの名前の記録（[`recording_names`]）
#[doc(hidden)]
pub type NameRecorder = Mutex<std::collections::BTreeSet<String>>;

/// f を呼び、その間に [`load_catalogs_shared`]（[`load_catalogs`]・[`resolve_qualified`] も）で引いたガラスカタログの名前（見つからなかったものと、使い回した
/// ものも）を並べて返す。フォルダを足した・外したときに、結果が変わりうるか（引いた名前の AGF が替わるか）の判定に使う。
/// `par` で分岐した作業スレッドの分も含める。入れ子にすると内側の分は外側にも入る
#[doc(hidden)]
pub fn recording_names<R>(f: impl FnOnce() -> R) -> (R, std::collections::BTreeSet<String>) {
    let rec = Arc::new(NameRecorder::default());
    let outer = crate::par::current();
    let c = crate::par::Ctx {
        glass_names: Some(rec.clone()),
        ..outer.clone()
    };
    let r = crate::par::with_ctx(&c, f);
    let names = std::mem::take(&mut *rec.lock_ok());
    if let Some(o) = outer.glass_names {
        o.lock_ok().extend(names.iter().cloned());
    }
    (r, names)
}

/// 引いたガラスカタログの名前を、今の計算の記録に足す（記録していなければ何もしない）
#[doc(hidden)]
pub fn note_names<S: AsRef<str>>(names: &[S]) {
    if let Some(r) = crate::par::current().glass_names {
        r.lock_ok()
            .extend(names.iter().map(|n| n.as_ref().to_string()));
    }
}

/// GCAT の順にカタログを探して読む（拡張の表に足した材料のカタログ（[`crate::usermaterial`]）が同じ名前のフォルダの
/// AGF より先、フォルダに無いカタログは同梱のもの、[`builtin`]）。同じ名前のガラスは先のカタログのもの。
/// 見つからないカタログ名は戻り値の 2 番目に返す（読めなかったカタログは「名前（理由）」の形で）。
pub fn load_catalogs(names: &[String], dirs: &[PathBuf]) -> (HashMap<String, Glass>, Vec<String>) {
    let (g, missing) = load_catalogs_shared(names, dirs);
    ((*g).clone(), missing)
}

/// カタログで名前を限ったガラスの名前（`名前@カタログ`）。同じ名前で値の違うガラスが前のカタログにあるとき、後の
/// カタログのものをこの名前で引く（.zmx の GCAT と、プロジェクトの glass_catalogs が違うときなど）
pub fn qualified(name: &str, catalog: &str) -> String {
    format!("{name}@{catalog}")
}

/// [`qualified`] の名前のカタログの中の名前（`@` の前。限っていなければそのまま）
pub fn base_name(name: &str) -> &str {
    name.split_once('@').map_or(name, |x| x.0)
}

/// カタログ g（名前 cat）のガラスを表 out に足す: 無い名前はそのまま、前のカタログに同じ名前で値の違うガラスが
/// あれば [`qualified`] の名前で（前のものは名前だけで引ける）
pub fn merge_catalog(out: &mut HashMap<String, Glass>, g: &HashMap<String, Glass>, cat: &str) {
    for (k, v) in g {
        match out.get(k) {
            None => {
                out.insert(k.clone(), v.clone());
            }
            Some(h) if h != v => {
                let c = if v.catalog.is_empty() {
                    cat
                } else {
                    v.catalog.as_str()
                };
                out.entry(qualified(k, c)).or_insert_with(|| v.clone());
            }
            Some(_) => {}
        }
    }
}

/// 表に無い [`qualified`] の名前（`名前@カタログ`）を足す: 表の 名前 がそのカタログのガラスならそれを、無ければ
/// カタログを dirs（無ければ同梱のもの）から読んで引く。引けなかった名前を返す
pub fn resolve_qualified<'a>(
    table: &mut HashMap<String, Glass>,
    names: impl IntoIterator<Item = &'a str>,
    dirs: &[PathBuf],
) -> Vec<String> {
    let mut missing = Vec::new();
    for n in names {
        let Some((base, cat)) = n.split_once('@') else {
            continue;
        };
        // 名前@カタログ#2: 同じ名前のカタログ 2 つとぶつかったときに付けた番号（引くのはそのカタログ）
        let cat = cat.split_once('#').map_or(cat, |x| x.0);
        if table.contains_key(n) {
            continue;
        }
        let g = match table
            .get(base)
            .filter(|g| g.catalog.eq_ignore_ascii_case(cat))
        {
            Some(g) => Some(g.clone()),
            None => load_catalogs_shared(&[cat.to_string()], dirs)
                .0
                .get(base)
                .cloned(),
        };
        match g {
            Some(g) => {
                table.insert(n.to_string(), g);
            }
            None => missing.push(n.to_string()),
        }
    }
    missing
}

/// [`load_catalogs`] と同じだが、結果を共有して返す。同じカタログ名・フォルダの組は使い回す（見つかった AGF の
/// 更新時刻と大きさが同じで、見つからないカタログがないとき）。差し替え探索などで系を組むたびに、フォルダを
/// 探して数千種のガラスの表を作り直さないため
pub fn load_catalogs_shared(
    names: &[String],
    dirs: &[PathBuf],
) -> (Arc<HashMap<String, Glass>>, Vec<String>) {
    type Key = (Vec<String>, Vec<PathBuf>);
    type Entry = (
        Vec<crate::vfs::PathStamp>,
        Vec<crate::vfs::PathStamp>,
        Arc<HashMap<String, Glass>>,
    );
    static CACHE: OnceLock<Mutex<HashMap<Key, Entry>>> = OnceLock::new();
    note_names(names);
    let key: Key = (names.to_vec(), dirs.to_vec());
    let cache = CACHE.get_or_init(Default::default);
    if let Some((dir_st, files, g)) = cache.lock_ok().get(&key) {
        if dir_st.iter().all(crate::vfs::PathStamp::matches)
            && files.iter().all(crate::vfs::PathStamp::matches)
        {
            crate::vfs::record_stamps(dir_st);
            crate::vfs::record_stamps(files);
            return (g.clone(), Vec::new());
        }
    }
    let dir_stamps: Vec<crate::vfs::PathStamp> =
        dirs.iter().map(crate::vfs::PathStamp::capture).collect();
    let mut out: HashMap<String, Glass> = HashMap::new();
    let mut missing = Vec::new();
    let mut files = Vec::new();
    // 読めなかった AGF・同梱のカタログ・読込中の書き換えがあったら使い回さない
    let mut complete = dir_stamps.iter().all(crate::vfs::PathStamp::is_valid);
    for name in names {
        // 拡張の表に足した材料のカタログ（フォルダの AGF より先。表は計算ごとに違いうるので使い回さない）
        if let Some(g) = crate::usermaterial::catalog(name) {
            merge_catalog(&mut out, &g, name);
            complete = false;
            continue;
        }
        let Some(e) = find_agf(name, dirs) else {
            // フォルダのどこにも無ければ同梱のカタログ。後でフォルダに置かれたら読み直すよう使い回さない
            match builtin::catalog(name) {
                Some(g) => {
                    merge_catalog(&mut out, &g, name);
                    complete = false;
                }
                None => missing.push(name.clone()),
            }
            continue;
        };
        match load_agf_shared_stamped(&e) {
            Ok((g, ps)) => {
                merge_catalog(&mut out, &g, name);
                if !ps.is_valid() {
                    complete = false;
                }
                files.push(ps);
            }
            Err(err) => {
                // 読めなかったカタログは理由つきで「見つからない」に入れる（黙って飛ばさない）
                complete = false;
                missing.push(format!("{name} ({err})"));
            }
        }
    }
    let out = Arc::new(out);
    if missing.is_empty() && complete {
        let mut c = cache.lock_ok();
        bound_cache(&mut c);
        c.insert(key, (dir_stamps, files, out.clone()));
    }
    (out, missing)
}

/// [`load_catalogs_shared`] の見つからない・読めなかったカタログを、ガラスが無いときの誤りに添える文にする
/// （空なら空。読めなかった理由が「カタログにない」の誤りに出るように）
pub fn missing_note(missing: &[String]) -> String {
    if missing.is_empty() {
        String::new()
    } else {
        let e = missing.join(", ");
        format!(" (catalogs not found or unreadable: {e})")
    }
}

/// ガラスがカタログに無いときの文の後ろに足す案内
pub const DIRS_HINT: &str =
    ". Pass catalog folders with --glass-dir (CLI), glass_dirs (serve, Python) or LENSBENCH_GLASSCAT";

/// 引数の後に探す既定のガラスのフォルダ（[`set_default_dirs`]。入口が環境変数 LENSBENCH_GLASSCAT から決める）
static DEFAULT_DIRS: std::sync::RwLock<Vec<PathBuf>> = std::sync::RwLock::new(Vec::new());

/// 引数の後に探す既定のガラスのフォルダを決める。CLI・Python・GUI の入口が [`crate::init_from_env`] で
/// LENSBENCH_GLASSCAT から決める（core は環境変数を読まない）
pub fn set_default_dirs(dirs: Vec<PathBuf>) {
    *DEFAULT_DIRS.write_ok() = dirs;
}

/// 既定のガラスのフォルダ: 計算の文脈で渡したもの（[`with_default_dirs`]）、無ければプロセスの既定（[`set_default_dirs`]）
pub fn default_dirs() -> Vec<PathBuf> {
    match crate::par::current().glass_dirs {
        Some(d) => d.to_vec(),
        None => DEFAULT_DIRS.read_ok().clone(),
    }
}

/// f を既定のガラスのフォルダ dirs の下で回す（プロセスの既定の代わり。文脈のほかの項目は引き継ぐ）。
/// 同じプロセスの場（serve の場など）ごとにフォルダを分けるのに使う。引き継がれるのは `par` の並列の作業のスレッドまで
pub fn with_default_dirs<R>(dirs: Vec<PathBuf>, f: impl FnOnce() -> R) -> R {
    let c = crate::par::Ctx {
        glass_dirs: Some(dirs.into()),
        ..crate::par::current()
    };
    crate::par::with_ctx(&c, f)
}

/// ガラスの検索パス: 引数、既定のフォルダ（[`set_default_dirs`]、入口が LENSBENCH_GLASSCAT から決める）
pub fn catalog_dirs(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = extra.to_vec();
    v.extend(default_dirs());
    v
}
