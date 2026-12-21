//! .zmx の評価関数の行（面の後、公差 TOL・マルチコンフィグ MNUM の前に、演算子の名前を鍵として字下げせずに書かれる行）。
//!
//! 行の欄は `名前 P1 P2 P3 P4 P5 P6 目標 重み P7 P8`（P1〜P8 は Merit Function Editor の Param1〜Param8 の列。
//! OpticStudio 26.1 で実測: 整数の列は整数、実数の列は 17 桁で書き、P7・P8 は目標・重みの後ろ）。BLNK の行は残りの文字が
//! コメント（ほかの行のコメントは保存されない）。Optimization Wizard の行の前には引数のない `DMFS` の行が入る（Wizard の
//! 設定は .zmx に残らない）。CONF n の後の行は構成 n で計算する。
//! 系を作るとき（[`super::build`]）は使わない。項への写し方は lensbench-design の `merit_zmx`。

use super::*;

/// 評価関数の 1 行
#[derive(Debug, Clone, PartialEq)]
pub struct MeritRow {
    /// 評価関数の行の番号（1 始まり、OpticStudio の Merit Function Editor の行の番号。OPGT・SUMM などが参照する番号）
    pub row: usize,
    /// ファイルの行番号（1 始まり。注意の文に使う）
    pub line: usize,
    /// 演算子の名前（4 文字、大文字）
    pub op: String,
    /// 名前の後の欄（数のまま、文字列）
    pub fields: Vec<String>,
    /// BLNK の行のコメント（名前の後の文字。前後の空白は除く）
    pub comment: String,
}

impl MeritRow {
    /// 1 行を読む。読めない行（名前が 4 文字の大文字・数字でない）も op にその語を入れて残す（[`Self::readable`] が偽。
    /// 項に写すときに注意にする）
    pub(super) fn parse(row: usize, line: usize, text: &str) -> MeritRow {
        let text = text.trim_end();
        let op = text.split_whitespace().next().unwrap_or("").to_string();
        let rest = text[op.len()..].trim();
        if op == "BLNK" {
            return MeritRow {
                row,
                line,
                op,
                fields: vec![],
                comment: rest.to_string(),
            };
        }
        MeritRow {
            row,
            line,
            op,
            fields: rest.split_whitespace().map(str::to_string).collect(),
            comment: String::new(),
        }
    }

    /// 名前が演算子の形（4 文字の大文字・数字）
    pub fn readable(&self) -> bool {
        self.op.len() == 4
            && self
                .op
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    }

    /// i 番目（0 始まり）の欄の数（無ければ 0）
    pub fn num(&self, i: usize) -> Result<f64> {
        match self.fields.get(i) {
            None => Ok(0.0),
            Some(v) => fv(v).map_err(|e| e.at(format!("zmx line {} ({})", self.line, self.op))),
        }
    }

    /// i 番目の欄の整数（Int1・Int2 など。小数は誤り）
    pub fn int(&self, i: usize) -> Result<i64> {
        let v = self.num(i)?;
        if v.fract() != 0.0 || !v.is_finite() || v.abs() > 1e15 {
            invalid!(
                "zmx line {} ({}): field {} must be an integer ({v})",
                self.line,
                self.op,
                i + 1
            );
        }
        Ok(v as i64)
    }
}

impl MeritRow {
    /// 書き出す行（`名前 P1 P2 P3 P4 P5 P6 目標 重み P7 P8`）。row・line は 0（書くときに決まる）
    pub fn new(op: &str, p: [f64; 8], target: f64, weight: f64) -> MeritRow {
        let v = [
            p[0], p[1], p[2], p[3], p[4], p[5], target, weight, p[6], p[7],
        ];
        MeritRow {
            row: 0,
            line: 0,
            op: op.to_string(),
            fields: v.iter().map(|&x| num_text(x)).collect(),
            comment: String::new(),
        }
    }

    /// コメントの行（BLNK）。改行は空白にする
    pub fn blank(comment: &str) -> MeritRow {
        MeritRow {
            row: 0,
            line: 0,
            op: "BLNK".into(),
            fields: vec![],
            comment: comment.replace(['\r', '\n'], " ").trim().to_string(),
        }
    }

    /// .zmx の 1 行（改行なし）
    pub fn text(&self) -> String {
        if self.op == "BLNK" {
            return format!("BLNK {}", self.comment);
        }
        let mut t = self.op.clone();
        for f in &self.fields {
            t.push(' ');
            t.push_str(f);
        }
        t
    }
}

/// 数を読み戻しで同じ値になる最短の表記で（整数は小数点なし）
fn num_text(v: f64) -> String {
    let s = format!("{v:?}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

/// .zmx の評価関数（行とレンズ単位）
#[derive(Debug, Clone, PartialEq)]
pub struct MeritFunction {
    pub rows: Vec<MeritRow>,
    /// レンズ単位の長さ [mm]（UNIT。長さの演算子の目標を mm に直すのに使う）
    pub lens_unit_mm: f64,
    /// マルチコンフィグの表の行（MCOV などの Op# の順、BLNK も 1 行）: 演算子・番号（面など）・PRAM のパラメータの番号（ほかは 0）
    pub mce: Vec<(String, i64, i64)>,
}

/// .zmx の評価関数（ファイルを読む）
pub fn merit_function(path: &Path) -> Result<MeritFunction> {
    merit_function_text(&read_zmx(path)?)
}

/// [`merit_function`] で、.zmx の中身をもう読んであるとき
pub fn merit_function_text(txt: &str) -> Result<MeritFunction> {
    let raw = parse_text(txt)?;
    let unit = sys_str(&raw, "UNIT", 0).unwrap_or("MM");
    let lens_unit_mm = match unit.to_ascii_uppercase().as_str() {
        "MM" => 1.0,
        "CM" => 10.0,
        "IN" => 25.4,
        "METER" | "M" => 1000.0,
        u => notimpl!("lens unit {u} (mm, cm, in, m)"),
    };
    Ok(MeritFunction {
        rows: raw.merit,
        lens_unit_mm,
        mce: raw.mce_rows,
    })
}
