//! .zmx の公差の行（Tolerance Data Editor。面・評価関数の後、多重構成 MNUM の前に `TOL 名前 Int1 Int2 Min Max …` の形で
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
    /// 多重構成の表の行（TMCO の Int1 の Op#）: 演算子・番号・PRAM のパラメータの番号
    pub mce: Vec<(String, i64, i64)>,
    /// 多重構成の構成の数（MNUM。表が無ければ 1）
    pub nconf: usize,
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
    Ok(TolData {
        rows,
        lens_unit_mm,
        mce: raw.mce_rows,
        nconf,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rows_in_order() {
        let txt = [
            "VERS 260327 42",
            "MODE SEQ",
            "UNIT IN X W X CM MR CPMM",
            "ENPD 10",
            "SURF 0",
            "  TYPE STANDARD",
            "  DISZ INFINITY",
            "SURF 1",
            "  STOP",
            "  TYPE STANDARD",
            "  DISZ 5",
            "SURF 2",
            "  TYPE STANDARD",
            "  DISZ 0",
            "EFFL 0 1 0 0 0 0 100 1 0 0",
            "TOL TOFF   0   0 0.0000000000000000E+00 0.0000000000000000E+00   0 0 0 0 0",
            "TOL TTHI   1   1 -5.0000000000000003E-02 5.0000000000000003E-02   0 0 0 0 0",
            "TOL TEDX   1   2 -2.0E-02 2.0E-02   0 0 0 0 0",
            "MNUM 1 1",
        ]
        .join("\n");
        let d = tolerance_data_text(&txt).unwrap();
        assert_eq!(d.lens_unit_mm, 25.4);
        assert_eq!(d.rows.len(), 3);
        assert_eq!(d.rows[1].op, "TTHI");
        assert_eq!(d.rows[1].row, 2);
        assert_eq!(d.rows[1].ints, [1, 1]);
        assert_eq!(d.rows[1].min, -0.05);
        assert_eq!(d.rows[2].ints, [1, 2]);
        assert_eq!(d.rows[2].max, 0.02);
        assert_eq!(d.rows[2].rest, vec![0.0; 5]);
    }
}
