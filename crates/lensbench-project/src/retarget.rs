//! 展開した系 1 つにした編集（serve の `set`・`edit`）を、同じプロジェクトの別の状態・BS の経路の系へ、面の名前
//! （[`FaceId`]）で当て直す。面の番号は状態で変わる（玉を外すなど）ので、番号のままでは別の面に当たる

use crate::edit_spec::{EditOp, Ref};
use crate::FaceId;

/// 編集した系（元）の面の番号から、当て直す系（先）の面の番号への表。面を入れる・消す編集を当てるたびに両方で合わせる
#[derive(Debug, Clone)]
pub struct Retarget {
    /// 元の面 i → 先の面（先に無ければ None）
    pair: Vec<Option<usize>>,
    /// 先の面の数
    len: usize,
    /// 面の並びが同じ（番号のまま当ててよい）
    same: bool,
    /// 面を入れる・消す編集を当てられず、表がもう合わない（後の面の編集は当てない）
    broken: bool,
}

impl Retarget {
    /// from・to は元・先の系の面ごとの名前（[`crate::SurfOrigin::face`]。物体面・像面は None）
    pub fn new(from: &[Option<FaceId>], to: &[Option<FaceId>]) -> Self {
        let same = from == to;
        // 範囲（ブロック・向き・何回目・座標ブレークか）ごとの面の数。元と先で数が違う範囲（状態がブロックの中身を
        // 替えたなど）は、同じ番号が別の面を指すので、先に無いものとする
        type Run<'f> = (&'f crate::NodePath, bool, usize, bool);
        fn runs(v: &[Option<FaceId>]) -> std::collections::HashMap<Run<'_>, usize> {
            let mut n = std::collections::HashMap::new();
            for f in v.iter().flatten() {
                *n.entry((&f.node, f.back, f.pass, f.cb)).or_insert(0) += 1;
            }
            n
        }
        let (nf, nt) = (runs(from), runs(to));
        let mut at = std::collections::HashMap::new();
        for (k, f) in to.iter().enumerate() {
            if let Some(f) = f {
                let r = (&f.node, f.back, f.pass, f.cb);
                if nf.get(&r) == nt.get(&r) {
                    at.insert(f, k);
                }
            }
        }
        let n = from.len();
        let pair = from
            .iter()
            .enumerate()
            .map(|(i, f)| match f {
                Some(f) => at.get(f).copied(),
                // 物体面と像面
                None if i == 0 => Some(0),
                None if i + 1 == n && !to.is_empty() => Some(to.len() - 1),
                None => None,
            })
            .collect();
        Retarget {
            pair,
            len: to.len(),
            same,
            broken: false,
        }
    }

    /// 面の並びが同じで、編集を番号のまま当ててよいか
    pub fn is_same(&self) -> bool {
        self.same
    }

    /// 元の面 i の先の面
    fn surf(&self, i: usize) -> Result<usize, String> {
        if self.broken {
            return Err(
                "an earlier change that inserted or deleted surfaces was not applied".into(),
            );
        }
        self.pair
            .get(i)
            .copied()
            .flatten()
            .ok_or_else(|| format!("surface {i} is not in this system"))
    }

    fn r(&self, r: &Ref) -> Result<Ref, String> {
        Ok(match r {
            Ref::Index(i) => Ref::Index(self.surf(*i)?),
            Ref::Name(n) => Ref::Name(n.clone()),
        })
    }

    fn spans(&self, v: &[[usize; 2]]) -> Result<Vec<[usize; 2]>, String> {
        v.iter()
            .map(|&[a, b]| {
                let (x, y) = (self.surf(a)?, self.surf(b)?);
                if y < x || y - x != b - a {
                    return Err(format!(
                        "surfaces {a} to {b} are not in the same order in this system"
                    ));
                }
                Ok([x, y])
            })
            .collect()
    }

    /// パラメータの名前（`3.t`・`surf:3.t`）の面の番号を先の面に。名前で書いた面・玉・群・系のパラメータはそのまま
    pub fn param(&self, name: &str) -> Result<String, String> {
        if self.same {
            return Ok(name.to_string());
        }
        let s = name.trim();
        let Some((t, k)) = s.rsplit_once('.') else {
            return Ok(name.to_string());
        };
        let (pre, t) = match t.strip_prefix("surf:") {
            Some(x) => ("surf:", x),
            None => ("", t),
        };
        match t.trim().parse::<usize>() {
            Ok(i) => Ok(format!("{pre}{}.{k}", self.surf(i)?)),
            Err(_) => Ok(name.to_string()),
        }
    }

    /// 編集の操作 1 つを先の系の面に読み替える。当てられなければ理由を返す（面が先の系に無いなど）。
    /// 面を入れる・消す操作は、返した操作を先の系に当てる前提で表も合わせる
    pub fn op(&mut self, op: &EditOp) -> Result<EditOp, String> {
        use EditOp::*;
        if self.same {
            return Ok(op.clone());
        }
        let mut o = op.clone();
        match &mut o {
            InsertSurface { at, .. } => {
                let b = self.surf(*at).inspect_err(|_| self.broken = true)?;
                for p in self.pair.iter_mut().flatten() {
                    if *p >= b {
                        *p += 1;
                    }
                }
                self.pair.insert(*at, Some(b));
                self.len += 1;
                *at = b;
            }
            DeleteSurface { surface } => {
                let Ref::Index(a) = *surface else {
                    self.broken = true;
                    return Err("a surface deleted by name can't be found in this system".into());
                };
                let b = self.surf(a).inspect_err(|_| self.broken = true)?;
                self.pair.remove(a);
                for p in self.pair.iter_mut().flatten() {
                    if *p > b {
                        *p -= 1;
                    }
                }
                self.len -= 1;
                *surface = Ref::Index(b);
            }
            SetSurface { surface, .. }
            | SetSurfaceType { surface, .. }
            | SetMaterial { surface, .. }
            | RemoveSolve { surface, .. }
            | RemoveMacroSolve { surface, .. }
            | SetSurfaceData { surface, .. } => *surface = self.r(surface)?,
            RemovePickup { dst, .. } => *dst = self.r(dst)?,
            SetStop(x) => x.surface = self.r(&x.surface)?,
            AddMacroSolve(x) => x.surface = self.r(&x.surface)?,
            AddPickup(x) => {
                x.dst = self.r(&x.dst)?;
                x.src = self.r(&x.src)?;
            }
            AddSolve(x) => {
                x.surface = self.r(&x.surface)?;
                if let Some(q) = &x.other {
                    x.other = Some(self.r(q)?);
                }
            }
            SetParam { param, .. }
            | SetConfigRow { param, .. }
            | SetConfigMaterials { param, .. }
            | SetConfigCoatings { param, .. }
            | AddConfigRow { param }
            | RemoveConfigRow { param }
            | RemoveConfigPickup { param, .. } => *param = self.param(param)?,
            SetConfigPickup { param, row, .. } => {
                *param = self.param(param)?;
                if let Some(r) = row {
                    *r = self.param(r)?;
                }
            }
            SetSystemData { data } => {
                if let Some(g) = data.get("glrs").and_then(|v| v.as_u64()) {
                    data.insert("glrs".into(), self.surf(g as usize)?.into());
                }
            }
            DefineUnit { spans, .. } => *spans = self.spans(spans)?,
            SetUnit { spans, .. } => {
                if let Some(v) = spans {
                    *v = self.spans(v)?;
                }
            }
            AddMech { part } => {
                part.surface = self.surf(part.surface)?;
                part.holds = part
                    .holds
                    .iter()
                    .map(|&j| self.surf(j))
                    .collect::<Result<_, _>>()?;
            }
            SetMech { part, .. } => {
                if let Some(j) = part.get("surface").and_then(|v| v.as_u64()) {
                    part.insert("surface".into(), self.surf(j as usize)?.into());
                }
                if let Some(v) = part.get("holds").and_then(|v| v.as_array()) {
                    let h: Vec<usize> = v
                        .iter()
                        .map(|x| {
                            x.as_u64()
                                .ok_or_else(|| "holds must be surface numbers".to_string())
                                .and_then(|j| self.surf(j as usize))
                        })
                        .collect::<Result<_, _>>()?;
                    part.insert("holds".into(), serde_json::json!(h));
                }
            }
            RemoveUnit { .. }
            | RemoveMech { .. }
            | SetConfigCount { .. }
            | SetConfig { .. }
            | InsertConfig { .. }
            | RemoveConfig { .. }
            | MakeThermal { .. } => {}
        }
        debug_assert!(self.pair.iter().flatten().all(|&p| p < self.len));
        Ok(o)
    }
}
