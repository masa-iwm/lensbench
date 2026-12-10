//! 面の値の変更をまとめる（複数の行への貼り付け・選んだ行全部への変更を 1 つの操作 [`Act::Batch`] に）

use super::{Act, Col};

impl Act {
    /// 文書の面の値を変える操作（[`Act::Batch`] にまとめるもの）
    pub(super) fn is_value(&self) -> bool {
        matches!(
            self,
            Act::Edit { .. } | Act::Fields { .. } | Act::Data { .. }
        )
    }
}

/// 面の値の変更が 2 つ以上なら [`Act::Batch`] 1 つにまとめる（ほかの操作・断った理由はそのまま後に）
pub(crate) fn batch(acts: Vec<Act>) -> Vec<Act> {
    let (vals, rest): (Vec<Act>, Vec<Act>) = acts.into_iter().partition(Act::is_value);
    let mut out = if vals.len() > 1 {
        vec![Act::Batch(vals)]
    } else {
        vals
    };
    out.extend(rest);
    out
}

/// 今の行 j の面の値の変更を、選んだ行 sel（j を含む 2 行以上のとき）の全部に広げて 1 つの操作に。変えられない
/// 行（ro が理由を返す行。Fields・Data は曲率半径の列で見る）は飛ばす。ほかの操作はそのまま
pub(crate) fn fan_out(
    acts: Vec<Act>,
    j: usize,
    sel: &[usize],
    ro: &dyn Fn(usize, Col) -> Option<String>,
) -> Vec<Act> {
    if sel.len() < 2 || !sel.contains(&j) {
        return acts;
    }
    let mut out = Vec::new();
    for a in acts {
        match a {
            Act::Edit { j: aj, col, value } if aj == j => {
                out.extend(
                    sel.iter()
                        .filter(|&&k| ro(k, col).is_none())
                        .map(|&k| Act::Edit {
                            j: k,
                            col,
                            value: value.clone(),
                        }),
                );
            }
            Act::Fields { j: aj, fields } if aj == j => {
                out.extend(sel.iter().filter(|&&k| ro(k, Col::R).is_none()).map(|&k| {
                    Act::Fields {
                        j: k,
                        fields: fields.clone(),
                    }
                }));
            }
            Act::Data { j: aj, data } if aj == j => {
                out.extend(
                    sel.iter()
                        .filter(|&&k| ro(k, Col::R).is_none())
                        .map(|&k| Act::Data {
                            j: k,
                            data: data.clone(),
                        }),
                );
            }
            a => out.push(a),
        }
    }
    batch(out)
}
