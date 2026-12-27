//! 光束の組（プロジェクトの `beams`）: 名前の検査、足す光束、折り返しの並びの選び方と、欄の選びの名前。値は文書の
//! `beams` にプロジェクトの形のまま持つ

use lensbench_docedit::beam_doc::{beam_ops, bs_faces, lens_ids, rename_beam_ops};
use lensbench_docedit::board::{ARMS, INTERFERENCE};
use lensbench_gui_base::argform::ArgSpec;
use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::{Beam, BeamRole, BsFace, Project, TurnFace};

/// 光束の並び v の誤り（プロジェクト p の検査と同じ: 名前の空・重なり・状態の名前と同じ・干渉の参照球の名前・無い状態・
/// 経路の文字・折り返す面のブロック）
pub fn problems(p: &Project, v: &[Beam]) -> Vec<String> {
    let has_state = |n: &str| has_state(p, n);
    let mut out = Vec::new();
    for (i, b) in v.iter().enumerate() {
        let n = b.name.trim();
        if n.is_empty() {
            out.push(trf("Beam {}: the name is empty", &[&(i + 1)]));
            continue;
        }
        if ["0", "ref", "reference"].contains(&n.to_ascii_lowercase().as_str()) {
            out.push(trf(
                "Beam {}: 0, ref and reference mean the reference sphere in interference",
                &[&n],
            ));
        }
        if v[..i].iter().any(|x| x.name.trim() == n) {
            out.push(trf("Two or more beams are named {}", &[&n]));
        }
        if has_state(n) {
            out.push(trf("Beam {}: a state has the same name", &[&n]));
        }
        if let Some(st) = &b.state {
            if !has_state(st) {
                out.push(trf("Beam {}: no state {}", &[&n, st]));
            }
        }
        if b.turn.iter().any(|t| t.block.trim().is_empty()) {
            out.push(trf("Beam {}: choose the lens to turn back at", &[&n]));
        }
    }
    out
}

fn has_state(p: &Project, name: &str) -> bool {
    p.states.iter().any(|s| s.name == name)
}

/// 役割の選び
pub const ROLES: [Option<BeamRole>; 4] = [
    None,
    Some(BeamRole::Sample),
    Some(BeamRole::Reference),
    Some(BeamRole::Stray),
];

pub fn role_label(r: Option<BeamRole>) -> &'static str {
    match r {
        None => tr("(none)"),
        Some(BeamRole::Sample) => tr("Sample beam"),
        Some(BeamRole::Reference) => tr("Reference beam"),
        Some(BeamRole::Stray) => tr("Stray light"),
    }
}

/// 打った字の経路（BS ごとの T・R。ほかの字は捨て、残らなければ None = 状態か系の経路）
pub fn path_of(t: &str) -> Option<String> {
    let path: String = t
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| matches!(c, 'T' | 'R'))
        .collect();
    (!path.is_empty()).then_some(path)
}

/// 名前だけの光束
fn plain(name: String) -> Beam {
    Beam {
        name,
        path: None,
        state: None,
        role: None,
        source: None,
        turn: Vec::new(),
        analyze: true,
    }
}

/// 干渉縞の 2 つの光束の引数を、文書 p の状態・光束から選ぶ欄にしたもの（ほかの解析では空。
/// 状態も光束も無い文書では、参照の側の参照球だけ）
pub fn arm_specs(cmd: &str, specs: &[ArgSpec], p: &Project) -> Vec<ArgSpec> {
    let names = (p.states.iter().map(|s| &s.name)).chain(p.beams.iter().map(|b| &b.name));
    let names: Vec<String> = names.cloned().collect();
    if cmd != INTERFERENCE {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (k, arm) in ARMS.into_iter().enumerate() {
        if k == 0 && names.is_empty() {
            continue;
        }
        let Some(mut s) = specs.iter().find(|s| s.name == arm).cloned() else {
            continue;
        };
        s.ty = "choice".into();
        s.choices.clone_from(&names);
        // 参照の側は参照球も（瞳の上だけ）。訳す名前の選択肢を先頭に置く
        if k == 1 {
            s.choices.insert(0, "ref".into());
            s.choice_labels = vec![n_("Reference sphere (on the pupil)")];
        }
        out.push(s);
    }
    out
}

/// `head` に番号を付けた、光束・状態と重ならない名前（`beam1`・`beam2`…）
fn new_name(p: &Project, head: &str) -> String {
    (1..)
        .map(|k| format!("{head}{k}"))
        .find(|n| p.beam(n).is_none() && !has_state(p, n))
        .unwrap_or_default()
}

/// 光束を 1 つ足す（名前は空いている `beam1`…）。足した光束の名前と、足した並び
pub fn added(p: &Project) -> (String, Vec<Beam>) {
    let name = new_name(p, "beam");
    let mut v = p.beams.clone();
    v.push(plain(name.clone()));
    (name, v)
}

/// 迷光の光束（BS の経路 path・折り返す面の並び turn）を文書 p に足す操作（非順次の経路の表から）。同じ光束が
/// あれば足さない。足した（か同じだった）光束の名前と、操作（同じだったら空）
pub fn add_stray(
    p: &Project,
    path: Option<String>,
    turn: Vec<TurnFace>,
) -> Result<(String, Vec<DocOp>), String> {
    let same = |b: &&Beam| b.path == path && b.turn == turn && b.state.is_none();
    if let Some(b) = p.beams.iter().find(same) {
        return Ok((b.name.clone(), Vec::new()));
    }
    let name = new_name(p, "stray");
    let mut v = p.beams.clone();
    v.push(Beam {
        path,
        role: Some(BeamRole::Stray),
        turn,
        ..plain(name.clone())
    });
    Ok((name, beam_ops(p, &v)?))
}

/// 光束 i の名前を to に変える操作。使えない名前（空・重なり・状態と同じ・参照球の名前）は理由の誤り
pub fn renamed(p: &Project, i: usize, to: &str) -> Result<Vec<DocOp>, String> {
    let mut v = p.beams.clone();
    let old = problems(p, &v);
    let b = v.get_mut(i).ok_or_else(|| format!("no beam {i}"))?;
    b.name = to.to_string();
    match problems(p, &v).into_iter().find(|e| !old.contains(e)) {
        Some(e) => Err(e),
        None => rename_beam_ops(p, i, to),
    }
}

/// tour の見本: 試験の腕（TR）と参照の腕（RR）の光束にする操作
pub fn tour_sample(p: &Project) -> Result<Vec<DocOp>, String> {
    let beam = |name: &str, path: &str, role| Beam {
        path: Some(path.into()),
        role: Some(role),
        ..plain(name.into())
    };
    beam_ops(
        p,
        &[
            beam("test_arm", "TR", BeamRole::Sample),
            beam("ref_arm", "RR", BeamRole::Reference),
        ],
    )
}

/// 光束を折り返せる所: 玉と、BS の面。折り返しごとに玉の id・面の番号（座標ブレークを除いて往路の番号で 0 から）・
/// 前の折り返しから何回目か。向きは折り返すごとに往・復・往…と入れ替わる。BS の面の折り返しは並びの最後だけ
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TurnPlaces {
    lenses: Vec<String>,
    bs: Vec<(String, Vec<BsFace>)>,
}

impl TurnPlaces {
    pub fn of(p: &Project) -> TurnPlaces {
        TurnPlaces {
            lenses: lens_ids(p),
            bs: bs_faces(p),
        }
    }

    /// 折り返せる BS `id` の面（玉なら None）
    pub fn faces(&self, id: &str) -> Option<&[BsFace]> {
        let x = self.bs.iter().find(|(x, _)| x == id);
        x.map(|(_, f)| f.as_slice())
    }

    /// 折り返し k（並びの後ろの番号なら新しい折り返し）に選べるブロック。今の値は一覧に残す（読んだファイルで途中の
    /// 行に BS があっても選び直せる）
    pub fn choices(&self, turn: &[TurnFace], k: usize) -> Vec<&str> {
        let last = k + 1 >= turn.len();
        let now = turn.get(k).map(|t| t.block.as_str());
        let bs = self.bs.iter().map(|(x, _)| x.as_str());
        (self.lenses.iter().map(String::as_str))
            .chain(bs.filter(|x| last || now == Some(*x)))
            .collect()
    }

    /// 折り返し k のブロックを選び直す（None は外す。並びの後ろの番号なら足す）。BS なら最初の面にし、玉の面の番号は
    /// 玉どうしなら残す
    pub fn choose(&self, turn: &mut Vec<TurnFace>, k: usize, id: Option<String>) {
        let Some(id) = id else {
            if k < turn.len() {
                turn.remove(k);
            }
            return;
        };
        let old = turn.get(k);
        let pass = old.map_or(0, |t| t.pass);
        let to = match self.faces(&id) {
            Some(f) => TurnFace {
                block: id,
                surface: None,
                face: f.first().copied(),
                pass,
            },
            None => TurnFace {
                pass,
                ..TurnFace::lens(id, old.and_then(|t| t.surface).unwrap_or(0))
            },
        };
        match turn.get_mut(k) {
            Some(t) => *t = to,
            None => turn.push(to),
        }
    }

    /// 後ろに折り返しを足せるなら、足す折り返し。最後の折り返しの後に、その向きでたどれる面: 戻る道は最後より手前の面
    /// （同じ玉の 1 つ前の面か、前の玉の面 0）、往路は先の面（同じ玉の次の面）。同じ玉・面 0 のままだとたどれない
    /// 組み合わせになる
    pub fn next(&self, turn: &[TurnFace]) -> Option<TurnFace> {
        let last = turn.last().filter(|t| t.face.is_none())?;
        let s = last.surface.unwrap_or(0);
        let mut t = TurnFace::lens(last.block.clone(), s);
        // 折り返しの数が奇数なら、次は戻る道で折り返す（1 つ目は往路、2 つ目は戻る道…）
        if turn.len().is_multiple_of(2) {
            t.surface = Some(s + 1);
        } else if s > 0 {
            t.surface = Some(s - 1);
        } else if let Some(k) = (self.lenses.iter())
            .position(|id| *id == last.block)
            .and_then(|k| k.checked_sub(1))
        {
            t.block.clone_from(&self.lenses[k]);
        }
        Some(t)
    }
}
