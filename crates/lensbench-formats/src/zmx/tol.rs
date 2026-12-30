//! .zmx の公差の行（Tolerance Data Editor。面・評価関数の後、マルチコンフィグ MNUM の前に `TOL 名前 Int1 Int2 Min Max …` の形で
//! 書かれる行）。
//!
//! 行の欄は `TOL 名前 Int1 Int2 Min Max Int3 …`（OpticStudio 26.1 で実測: 名前・Int1・Int2 の後に Min・Max を 17 桁で、
//! 残りは整数の欄）。行の番号（1 始まり）は Tolerance Data Editor の行の番号。系を作るとき（[`super::build`]）は使わない。
//! 公差の設定への写し方は lensbench-design の `tol_zmx`。

use super::*;

/// 公差の 1 行
#[derive(Debug, Clone, PartialEq)]
pub struct TolRow {
    /// Tolerance Data Editor の行の番号（1 始まり）
    pub row: usize,
    /// 演算子の名前（4 文字、大文字）
    pub op: String,
    /// Int1・Int2
    pub ints: [i64; 2],
    /// Min・Max（ファイルのまま。長さはレンズ単位）
    pub min: f64,
    pub max: f64,
    /// Max の後の欄（数のまま）
    pub rest: Vec<f64>,
}

/// .zmx の公差の行とレンズ単位
#[derive(Debug, Clone, PartialEq)]
pub struct TolData {
    pub rows: Vec<TolRow>,
    /// レンズ単位の長さ [mm]（UNIT）
    pub lens_unit_mm: f64,
    /// マルチコンフィグの表の行（TMCO の Int1 の Op#）: 演算子・番号・PRAM のパラメータの番号
    pub mce: Vec<(String, i64, i64)>,
    /// マルチコンフィグの構成の数（MNUM。表が無ければ 1）
    pub nconf: usize,
    /// 矢高を次の面に足すだけの面（Composite）と、足した先の面
    pub composites: Vec<(usize, usize)>,
}

/// .zmx の公差の行（ファイルを読む）
pub fn tolerance_data(path: &Path) -> Result<TolData> {
    tolerance_data_text(&read_zmx(path)?)
}

/// [`tolerance_data`] で、.zmx の中身をもう読んであるとき
pub fn tolerance_data_text(txt: &str) -> Result<TolData> {
    let raw = parse_text(txt)?;
    let lens_unit_mm = merit::merit_function_text(txt)?.lens_unit_mm;
    let mut rows = Vec::new();
    for (i, f) in raw.sysl.get("TOL").into_iter().flatten().enumerate() {
        let row = i + 1;
        let at = |k: usize| -> Result<f64> {
            fv(f.get(k).map_or("0", String::as_str))
                .map_err(|e| e.at(format!("zmx tolerance row {row}")))
        };
        let int = |k: usize| -> Result<i64> {
            let v = at(k)?;
            if v.fract() != 0.0 || !v.is_finite() || v.abs() > 1e15 {
                invalid!("zmx tolerance row {row}: Int{} must be an integer ({v})", k);
            }
            Ok(v as i64)
        };
        let op = f.first().cloned().unwrap_or_default().to_ascii_uppercase();
        rows.push(TolRow {
            row,
            ints: [int(1)?, int(2)?],
            min: at(3)?,
            max: at(4)?,
            rest: (5..f.len()).map(at).collect::<Result<_>>()?,
            op,
        });
    }
    let nconf = raw
        .sysl
        .get("MNUM")
        .and_then(|v| v.first())
        .and_then(|f| f.first())
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(1)
        .max(1);
    let addons = (0..raw.surfs.len()).filter(|&k| raw.surfs[k].composite);
    let composites = addons
        .filter_map(|k| Some((k, composite::base_of(&raw, k)?)))
        .collect();
    Ok(TolData {
        composites,
        rows,
        lens_unit_mm,
        mce: raw.mce_rows,
        nconf,
    })
}
