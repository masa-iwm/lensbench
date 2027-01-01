//! プリズムのブロック（`"type": "prism"`）: 直角プリズム・ダハ（直交 2 枚鏡）・コーナーキューブ・ナイフエッジの
//! 直角プリズムミラー・斜面の外側が鏡の直角プリズムミラー。
//!
//! 形はブロックの座標（入る光軸が +z、原点は光軸がブロックに入る基準の点）に固定し、光が当たる面を順に座標ブレークで
//! その位置へ移して足す（BS と同じ）。
//!
//! - 反射面の順（`order`、コーナーキューブは 6 通り）は、省くと光軸（傾け・ずらした後の形での）が通る順。光束ごとに
//!   変えるときは状態の `set` で `order` を書き、光束の `state` で当てる（BS の経路と同じ）
//! - 直交する鏡（ダハ・コーナーキューブ）の反射は順によらず同じ向き・同じ光線になる。`clip` を立てない限り反射面は
//!   切らず、順を選ぶのは偏光（区画ごとの s・p の基底）だけに効く。`clip` を立てると反射面を本当の形（四分円・
//!   長方形）で切り、その順の区画を通る光だけが残る（6 つの順の光束の和が全体）
//! - 切らない反射面は系の `mirror_sets` に組で書き、図は光線ごとに本当に当たる順で描き直す。光軸が入る点・出る点
//!   （面の頂点に無い）は系の `ports` に書き、寸法線の端にする
//! - 中実の反射面は、膜が無ければガラスと空気の境の内部全反射（偏光の位相も）。膜があれば境の膜込みの反射。
//!   中空の反射面は空気中の鏡（膜が無ければ理想の鏡）
//! - 置き方の偏心・傾きは取り付けのずれ（ステージのピッチ・ヨー・ロール）: 面だけを動かし、後ろのブロックの光軸は
//!   ずれの無い形での光軸のまま。戻りの角度と横ずれは光線に出る。`roll`・`rotate`・`offset` は形の置き方で、光軸が従う
//! - 後ろのブロックの光軸: ずれの無い形で光軸をたどった出口の向き。原点は、戻る（出口の向きが入りの逆を向く）形では
//!   出口の光軸がブロックの基準の面（ブロックの座標の z = 0）を切る点、ほかは最後の面の上の点

use std::collections::BTreeMap;

use lensbench_core::math::{
    add, col, cross, dot, mm, mtv, mv, norm, normalize, rot, scale, sub, M3, V3,
};
use lensbench_core::surface::{Aperture, Material, Reflect, Surface, Tilt};
use lensbench_core::system::apply_cb;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Ctx, Place};

/// プリズムの種類
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrismKind {
    /// 直角プリズム（中実）。使い方は `mode`
    #[default]
    RightAngle,
    /// ダハ（直交する 2 枚の鏡、中空の V ブロック）。稜は光軸に直交し、稜に直交する面の中だけで折り返す
    Roof,
    /// コーナーキューブ（互いに直交する 3 面）。`glass` があれば中実（入口の面と内部全反射）、無ければ中空（鏡 3 枚）
    CornerCube,
    /// ナイフエッジの直角プリズムミラー: 2 つの脚の面の外側が鏡で、稜が光に向く。当たった側の面で 90° 曲げる
    KnifeEdge,
    /// 斜面の外側が鏡の直角プリズムミラー: 斜面の外側で 90° 曲げる（光はプリズムに入らない）。光軸は斜面の中心に当たる
    HypotenuseMirror,
}

/// 直角プリズムの使い方
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RightUse {
    /// 脚の面から入り、斜面の内部反射で 90° 曲げて、もう一方の脚の面から出る
    #[default]
    Fold,
    /// 斜面から入り、2 つの脚の面の内部反射で折り返して斜面から出る（稜に直交する面の中だけで戻る）
    Retro,
}

/// prism ブロックの中身（[`crate::Block::Prism`]）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct PrismSpec {
    /// 種類（省略は `right_angle`）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub kind: PrismKind,
    /// 寸法 [mm]: 直角プリズム・ダハ・ナイフエッジ・斜面の鏡は脚の面の幅（稜から縁まで）、コーナーキューブは入口の円の直径
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub size: f64,
    /// 稜の長さ [mm]（直角プリズム・ダハ・ナイフエッジ・斜面の鏡。0 か省略で size と同じ）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub length: f64,
    /// コーナーキューブの入口の面（中空では縁の面）から頂点までの深さ [mm]。0 か省略で size/√2（入口の円が 3 面の
    /// 縁の三角形に内接する深さ）。それより浅くはできない
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub depth: f64,
    /// ガラス（直角プリズムは要る。コーナーキューブは書けば中実。ダハ・ナイフエッジ・斜面の鏡は書けない）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub glass: String,
    /// 直角プリズムの使い方（fold・retro）。省くと fold、カタログのプリズム（`source`）では品に書いた使い方
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "RightUse")]
    pub mode: Option<RightUse>,
    /// 形を光軸のまわりに回す角 [deg]。0 では、直角プリズム（fold）・ナイフエッジ・斜面の鏡は y–z の面の中で曲げ、ダハ・
    /// 直角プリズム（retro）の稜は x に平行、コーナーキューブの稜の 1 本（面 b と c の間）は y–z の面の −y の側
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub roll: f64,
    /// 形を X・Y 軸のまわりに回す角 [deg]（ブロックの基準の点のまわり、`roll` の後に x → y の順。座標ブレークの傾きと
    /// 同じ向き）。光軸が従う: 後ろのブロックの光軸は、回した形で光軸をたどった出口の向き（直角プリズムを 90° 以外で
    /// 折る、ダハ・ナイフエッジの向きを変えるなど）。取り付けのずれ（置き方の `tilt`）と違い、光軸も回る
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub rotate: [f64; 2],
    /// 形の位置 x・y [mm]（光軸からのずらし。稜・頂点の位置。`roll`・`rotate` の後に、入る光軸に直交にずらす）。光軸は
    /// 通った光線に従う（遅延線で V ブロックの片側に当てるなど）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub offset: [f64; 2],
    /// 反射面の膜の既定（膜ファイル・LBCM の名前）。空なら中実は内部全反射、中空・ナイフエッジ・斜面の鏡は理想の鏡
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub coat: String,
    /// 透過する面の膜の既定（空なら膜なし）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ar: String,
    /// 面ごとの膜（面の名前: 反射面 a・b・c、入口 front（コーナーキューブ）、直角プリズムは in・hyp・out（fold）か
    /// hyp・a・b（retro）、斜面の鏡は hyp。直角プリズムの脚の面はどちらの名前でも書け、使い方の名前の膜が当たる）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub faces: BTreeMap<String, String>,
    /// 反射面の順（面の名前を当たる順に並べる、例 "bca"）。省くと光軸が通る順
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub order: String,
    /// 反射面を本当の形で切る（その順の区画を通る光だけを残す）。省くと、順を選べるダハ・コーナーキューブ・直角
    /// プリズム（retro）の反射面は切らない（光線は順によらず同じ）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub clip: bool,
}

/// 面での作用
#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    /// ガラスへ入る
    Enter,
    /// 空気へ出る
    Leave,
    /// ガラスの中の反射（境の反射）
    Inner,
    /// 空気中の鏡
    Mirror,
}

/// プリズムの面（ブロックの座標）
#[derive(Clone, Debug)]
pub(crate) struct Face {
    /// 頂点（面の局所座標の原点）
    pub o: V3,
    /// 面の局所座標の軸（列、z が法線）
    pub r: M3,
    pub ap: Aperture,
    pub semi: f64,
    pub name: &'static str,
}

/// 光軸の上の点で面の縁を見るときの余裕（寸法に対する比）
const EDGE_TOL: f64 = 1e-9;

fn rect(hx: f64, hy: f64, dx: f64, dy: f64) -> Aperture {
    Aperture::Rect { hx, hy, dx, dy }
}

/// 列 x・y から z = x × y の回転
fn frame(x: V3, y: V3) -> M3 {
    let z = cross(x, y);
    [[x[0], y[0], z[0]], [x[1], y[1], z[1]], [x[2], y[2], z[2]]]
}

/// 面 n で反射する鏡映（I − 2nnᵀ）
fn householder(n: V3) -> M3 {
    let mut m = [[0.0; 3]; 3];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = f64::from(u8::from(i == j)) - 2.0 * n[i] * n[j];
        }
    }
    m
}

/// プリズムの光軸をたどる屈折率の条件（`Ctx::axis_wave`）をプロジェクト（構成を当てた後）から作る。
/// 主波長の番号が範囲の外なら d 線（展開の始めで番号を確かめるので、ふつうは起こらない）
pub(crate) fn axis_wave(p: &crate::model::Project) -> (f64, f64, f64, bool) {
    (
        p.wavelengths
            .get(p.primary.wrapping_sub(1))
            .map_or(0.587_561_8, |w| w.um),
        p.environment.temperature_c,
        p.environment.pressure_atm,
        p.environment.adjust_index,
    )
}

/// 単位ベクトル a を b へ移す最小の回転（Rodrigues）。a と b が同じ向きなら恒等。
/// 逆向き（1 + c → 0）は扱わない: 使う所は鏡像の出口の z を、それを屈折させただけの向きへ寄せるので、
/// 二つの角は全反射の手前の屈折の曲がり（90° 未満）しか離れない
fn turn_to(a: V3, b: V3) -> M3 {
    let v = cross(a, b);
    let c = dot(a, b);
    if norm(v) < 1e-15 && c > 0.0 {
        return lensbench_core::math::I3;
    }
    // R = I + [v]× + [v]×² / (1 + c)
    let k = [[0.0, -v[2], v[1]], [v[2], 0.0, -v[0]], [-v[1], v[0], 0.0]];
    let k2 = mm(&k, &k);
    let mut r = lensbench_core::math::I3;
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] += k[i][j] + k2[i][j] / (1.0 + c);
        }
    }
    r
}

fn det(m: &M3) -> f64 {
    dot(col(m, 0), cross(col(m, 1), col(m, 2)))
}

impl PrismSpec {
    /// 直角プリズムの使い方（省けば fold）
    pub fn use_mode(&self) -> RightUse {
        self.mode.unwrap_or_default()
    }

    /// 形の座標 → ブロックの座標: p ↦ m·p + o（`roll` → `rotate` の x → y → `offset`）
    fn shape(&self) -> (M3, V3) {
        let m = mm(
            &mm(&rot(0, self.rotate[0]), &rot(1, self.rotate[1])),
            &rot(2, self.roll),
        );
        (m, [self.offset[0], self.offset[1], 0.0])
    }

    fn len(&self) -> f64 {
        if self.length > 0.0 {
            self.length
        } else {
            self.size
        }
    }

    fn solid(&self) -> bool {
        match self.kind {
            PrismKind::RightAngle => true,
            PrismKind::CornerCube => !self.glass.is_empty(),
            PrismKind::Roof | PrismKind::KnifeEdge | PrismKind::HypotenuseMirror => false,
        }
    }

    /// コーナーキューブの深さ
    fn depth(&self) -> f64 {
        if self.depth > 0.0 {
            self.depth
        } else {
            0.5 * self.size * std::f64::consts::SQRT_2
        }
    }

    /// 反射面の名前（順に書ける面）
    fn mirrors(&self) -> &'static [&'static str] {
        match (self.kind, self.use_mode()) {
            (PrismKind::CornerCube, _) => &["a", "b", "c"],
            (PrismKind::RightAngle, RightUse::Fold) | (PrismKind::HypotenuseMirror, _) => &["hyp"],
            (PrismKind::RightAngle, RightUse::Retro) | (PrismKind::Roof, _) => &["a", "b"],
            (PrismKind::KnifeEdge, _) => &["a", "b"],
        }
    }

    /// 膜を書ける面の名前。直角プリズムの脚の面は fold で in・out、retro で a・b と呼び、どちらの名前も書ける（使い方の
    /// 名前の膜が当たる。カタログの品は両方に書けば、置くときの使い方によらず脚に膜が付く）
    fn face_names(&self) -> Vec<&'static str> {
        match self.kind {
            PrismKind::CornerCube if self.solid() => vec!["front", "a", "b", "c"],
            PrismKind::CornerCube => vec!["a", "b", "c"],
            PrismKind::RightAngle => vec!["in", "hyp", "out", "a", "b"],
            PrismKind::Roof | PrismKind::KnifeEdge => vec!["a", "b"],
            PrismKind::HypotenuseMirror => vec!["hyp"],
        }
    }

    /// 順を選べる（同じ光線になる順が 2 つ以上ある）か
    fn ordered(&self) -> bool {
        !matches!(
            (self.kind, self.use_mode()),
            (PrismKind::RightAngle, RightUse::Fold)
                | (PrismKind::KnifeEdge, _)
                | (PrismKind::HypotenuseMirror, _)
        )
    }

    pub(crate) fn check(&self, id: &str) -> lensbench_core::Result<()> {
        let name = if id.is_empty() { "prism" } else { id };
        let e = |why: &str| {
            Err(lensbench_core::Error::Invalid(format!(
                "prism {name}: {why}"
            )))
        };
        if self.size.is_nan() || self.size <= 0.0 || !self.size.is_finite() {
            return e("size must be positive");
        }
        if self.length < 0.0 || !self.length.is_finite() {
            return e("length must be positive");
        }
        match self.kind {
            PrismKind::RightAngle if self.glass.is_empty() => {
                return e("a right-angle prism needs glass")
            }
            PrismKind::Roof | PrismKind::KnifeEdge if !self.glass.is_empty() => {
                return e("a roof or knife-edge mirror has no glass (it reflects on the outside)")
            }
            PrismKind::HypotenuseMirror if !self.glass.is_empty() => return e(
                "a hypotenuse mirror has no glass (it reflects on the outside of the hypotenuse)",
            ),
            _ => {}
        }
        if self.kind != PrismKind::RightAngle && self.use_mode() != RightUse::Fold {
            return e("mode is only for a right-angle prism");
        }
        if self.kind == PrismKind::CornerCube {
            let min = 0.5 * self.size * std::f64::consts::SQRT_2;
            if self.depth != 0.0 && self.depth < min * (1.0 - 1e-12) {
                return e(&format!(
                    "depth must be at least size/√2 = {min} (the circle must fit in the three faces)"
                ));
            }
        } else if self.depth != 0.0 {
            return e("depth is only for a corner cube");
        }
        let names = self.face_names();
        if let Some(k) = self.faces.keys().find(|k| !names.contains(&k.as_str())) {
            return e(&format!(
                "no {k} in faces (faces that can take a coating: {})",
                names.join(", ")
            ));
        }
        self.order_list()
            .map_err(|why| format!("prism {name}: {why}"))?;
        Ok(())
    }

    /// 書いた順（反射面の番号の並び。[`Self::mirrors`] の番号）。省けば None
    fn order_list(&self) -> Result<Option<Vec<usize>>, String> {
        if self.order.is_empty() {
            return Ok(None);
        }
        let names = self.mirrors();
        let v: Vec<usize> = self
            .order
            .chars()
            .map(|c| {
                names
                    .iter()
                    .position(|n| n.len() == 1 && n.starts_with(c.to_ascii_lowercase()))
                    .ok_or_else(|| format!("no face {c} in order"))
            })
            .collect::<Result<_, _>>()?;
        let want = if self.kind == PrismKind::KnifeEdge {
            1
        } else {
            names.len()
        };
        let mut s = v.clone();
        s.sort_unstable();
        s.dedup();
        if v.len() != want || s.len() != want || names.len() == 1 {
            let all: String = names.iter().map(|n| n.to_string()).collect();
            return Err(if self.kind == PrismKind::KnifeEdge {
                "order is one face, a or b".to_string()
            } else if names.len() == 1 {
                "a folding right-angle prism has no order".to_string()
            } else {
                format!("order lists each of the faces {all} once")
            });
        }
        Ok(Some(v))
    }

    /// 反射面の順の候補（[`Self::mirrors`] の番号の並び、辞書の順）
    fn orders(&self) -> Vec<Vec<usize>> {
        match (self.kind, self.mirrors().len()) {
            (PrismKind::KnifeEdge, _) => vec![vec![0], vec![1]],
            (_, 1) => vec![vec![0]],
            (_, 2) => vec![vec![0, 1], vec![1, 0]],
            _ => vec![
                vec![0, 1, 2],
                vec![0, 2, 1],
                vec![1, 0, 2],
                vec![1, 2, 0],
                vec![2, 0, 1],
                vec![2, 1, 0],
            ],
        }
    }

    fn coat_of(&self, name: &str, reflect: bool) -> String {
        let c = self.faces.get(name).cloned().unwrap_or_else(|| {
            if reflect {
                self.coat.clone()
            } else {
                self.ar.clone()
            }
        });
        // 中空の反射面は、膜が無ければ理想の鏡（膜の無い鏡の面は金属の基板の Fresnel で反射するので、理想膜で）
        if c.is_empty() && reflect && !self.solid() {
            "I.0".into()
        } else {
            c
        }
    }

    /// 透過する面（入口・出口）と反射面（[`Self::mirrors`] の順）。ブロックの座標で、`roll`・`rotate`・`offset` を当てた形
    fn faces(&self) -> (Vec<Face>, Vec<Face>) {
        let s2 = std::f64::consts::FRAC_1_SQRT_2;
        let a = self.size;
        let l = self.len();
        let ex = [1.0, 0.0, 0.0];
        let (through, mirrors) = match (self.kind, self.use_mode()) {
            (PrismKind::CornerCube, _) => {
                let h = self.depth();
                let apex = [0.0, 0.0, h];
                // 頂点から入口へ向かう 3 本の稜（互いに直交、光軸と同じ角）。稜 k は面 k の法線
                let s23 = (2.0f64 / 3.0).sqrt();
                let s13 = (1.0f64 / 3.0).sqrt();
                let edge = |k: usize| {
                    let t = (90.0 + 120.0 * k as f64).to_radians();
                    [s23 * t.cos(), s23 * t.sin(), -s13]
                };
                let e = [edge(0), edge(1), edge(2)];
                // 面 k は稜 k+1 と k+2 の張る四分円。入口の面より後ろ（z ≥ 0）は稜の長さ h√3 の正方形に入る
                let q = h * 3f64.sqrt();
                let m = |k: usize, name| {
                    let (x, y) = (e[(k + 1) % 3], e[(k + 2) % 3]);
                    Face {
                        o: apex,
                        r: frame(x, y),
                        ap: rect(0.5 * q, 0.5 * q, 0.5 * q, 0.5 * q),
                        semi: q * std::f64::consts::SQRT_2,
                        name,
                    }
                };
                let r = 0.5 * a;
                let front = Face {
                    o: [0.0; 3],
                    r: lensbench_core::math::I3,
                    ap: Aperture::Circular {
                        min: 0.0,
                        max: r,
                        dx: 0.0,
                        dy: 0.0,
                        hdx: 0.0,
                        hdy: 0.0,
                    },
                    semi: r,
                    name: "front",
                };
                let through = if self.solid() { vec![front] } else { vec![] };
                (through, vec![m(0, "a"), m(1, "b"), m(2, "c")])
            }
            (PrismKind::Roof, _) | (PrismKind::RightAngle, RightUse::Retro) => {
                // 稜は x に平行で z = a/√2、脚の面は ±y へ 45° で開き、縁が z = 0
                let d = a * s2;
                let apex = [0.0, 0.0, d];
                let leg = |sy: f64, name| {
                    let y = [0.0, sy * s2, -s2];
                    let (x, y) = if sy > 0.0 {
                        (ex, y)
                    } else {
                        (scale(ex, -1.0), y)
                    };
                    Face {
                        o: apex,
                        r: frame(x, y),
                        ap: rect(0.5 * l, 0.5 * a, 0.0, 0.5 * a),
                        semi: (0.25 * l * l + a * a).sqrt(),
                        name,
                    }
                };
                let through = if self.solid() {
                    vec![Face {
                        o: [0.0; 3],
                        r: lensbench_core::math::I3,
                        ap: rect(0.5 * l, d, 0.0, 0.0),
                        semi: (0.25 * l * l + d * d).sqrt(),
                        name: "hyp",
                    }]
                } else {
                    vec![]
                };
                (through, vec![leg(1.0, "a"), leg(-1.0, "b")])
            }
            (PrismKind::RightAngle, RightUse::Fold) => {
                // 入口の脚は z = 0（y は ±a/2）、斜面は (0, 0, a/2) を通り法線 (0, 1, −1)/√2、出口の脚は y = a/2
                let h = 0.5 * a;
                let semi = (0.25 * l * l + h * h).sqrt();
                let input = Face {
                    o: [0.0; 3],
                    r: lensbench_core::math::I3,
                    ap: rect(0.5 * l, h, 0.0, 0.0),
                    semi,
                    name: "in",
                };
                let out = Face {
                    o: [0.0, h, h],
                    r: frame(ex, [0.0, 0.0, -1.0]),
                    ap: rect(0.5 * l, h, 0.0, 0.0),
                    semi,
                    name: "out",
                };
                let hyp = Face {
                    o: [0.0, 0.0, h],
                    r: frame(ex, [0.0, s2, s2]),
                    ap: rect(0.5 * l, a * s2, 0.0, 0.0),
                    semi: (0.25 * l * l + 0.5 * a * a).sqrt(),
                    name: "hyp",
                };
                (vec![input, out], vec![hyp])
            }
            (PrismKind::KnifeEdge, _) => {
                // 稜は x に平行で原点、面 a は +y・+z へ 45°（+y へ曲げる）、面 b は −y・+z へ
                let leg = |sy: f64, name| {
                    let y = [0.0, sy * s2, s2];
                    let x = if sy > 0.0 { scale(ex, -1.0) } else { ex };
                    Face {
                        o: [0.0; 3],
                        r: frame(x, y),
                        ap: rect(0.5 * l, 0.5 * a, 0.0, 0.5 * a),
                        semi: (0.25 * l * l + a * a).sqrt(),
                        name,
                    }
                };
                (vec![], vec![leg(1.0, "a"), leg(-1.0, "b")])
            }
            (PrismKind::HypotenuseMirror, _) => {
                // 斜面は原点が中心で法線 (0, 1, −1)/√2（光の来る側、+y へ曲げる）。立体は斜面の後ろ（z ≥ y）
                let hyp = Face {
                    o: [0.0; 3],
                    r: frame(scale(ex, -1.0), [0.0, s2, s2]),
                    ap: rect(0.5 * l, a * s2, 0.0, 0.0),
                    semi: (0.25 * l * l + 0.5 * a * a).sqrt(),
                    name: "hyp",
                };
                (vec![], vec![hyp])
            }
        };
        let (rz, off) = self.shape();
        let place = |f: Face| Face {
            o: add(mv(&rz, f.o), off),
            r: mm(&rz, &f.r),
            ..f
        };
        (
            through.into_iter().map(place).collect(),
            mirrors.into_iter().map(place).collect(),
        )
    }

    /// 立体の本当の形（場面で使う）を形の座標で: 内側の条件と、中実の立体を閉じる順次の系に無い面
    fn outline_shape(&self) -> (Vec<crate::solid::Cut>, Vec<crate::solid::Side>) {
        use crate::solid::{Cut, Side, SideShape};
        let s2 = std::f64::consts::FRAC_1_SQRT_2;
        let a = self.size;
        let hl = 0.5 * self.len();
        let half = |n: V3, d: f64| Cut::Half { n, d };
        // |x| ≤ 稜の長さの半分
        let ends = [half([1.0, 0.0, 0.0], hl), half([-1.0, 0.0, 0.0], hl)];
        // 稜の両端の面（法線 ±x、原点は x = ±l/2 の (y, z)）
        let end_faces = |y: f64, z: f64, extent: f64| {
            vec![
                Side {
                    o: [hl, y, z],
                    r: frame([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
                    shape: SideShape::Plane { extent },
                },
                Side {
                    o: [-hl, y, z],
                    r: frame([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
                    shape: SideShape::Plane { extent },
                },
            ]
        };
        let below = half([0.0, 0.0, -1.0], 0.0);
        match (self.kind, self.use_mode()) {
            (PrismKind::CornerCube, _) => {
                let h = self.depth();
                let apex = [0.0, 0.0, h];
                let s23 = (2.0f64 / 3.0).sqrt();
                let s13 = (1.0f64 / 3.0).sqrt();
                let mut cuts = vec![
                    below,
                    Cut::Round {
                        o: [0.0; 3],
                        u: [0.0, 0.0, 1.0],
                        r: 0.5 * a,
                    },
                ];
                // 3 本の稜の張る角の中: (p − 頂点)·e_k ≥ 0
                for k in 0..3 {
                    let t = (90.0 + 120.0 * k as f64).to_radians();
                    let e = [s23 * t.cos(), s23 * t.sin(), -s13];
                    cuts.push(half(scale(e, -1.0), -dot(e, apex)));
                }
                let sides = if self.solid() {
                    vec![Side {
                        o: [0.0; 3],
                        r: lensbench_core::math::I3,
                        shape: SideShape::Cylinder {
                            r: 0.5 * a,
                            z0: 0.0,
                            z1: h,
                        },
                    }]
                } else {
                    Vec::new()
                };
                (cuts, sides)
            }
            (PrismKind::Roof, _) | (PrismKind::RightAngle, RightUse::Retro) => {
                // 稜は z = a/√2、脚の面 z ± y = a/√2、縁が z = 0
                let d = a * s2;
                let mut cuts = vec![below, half([0.0, 1.0, 1.0], d), half([0.0, -1.0, 1.0], d)];
                cuts.extend(ends);
                let sides = if self.solid() {
                    end_faces(0.0, 0.5 * d, 2.0 * a)
                } else {
                    Vec::new()
                };
                (cuts, sides)
            }
            (PrismKind::RightAngle, RightUse::Fold) => {
                // 入口 z = 0、出口 y = a/2、斜面 z − y = a/2
                let h = 0.5 * a;
                let mut cuts = vec![below, half([0.0, 1.0, 0.0], h), half([0.0, -1.0, 1.0], h)];
                cuts.extend(ends);
                (cuts, end_faces(0.0, h, 2.0 * a))
            }
            (PrismKind::KnifeEdge, _) => {
                // 面 a は z = y（y ≥ 0）、面 b は z = −y、縁は z = a/√2
                let mut cuts = vec![
                    half([0.0, 1.0, -1.0], 0.0),
                    half([0.0, -1.0, -1.0], 0.0),
                    half([0.0, 0.0, 1.0], a * s2),
                ];
                cuts.extend(ends);
                (cuts, Vec::new())
            }
            (PrismKind::HypotenuseMirror, _) => {
                // 斜面 z = y（端は ±(0, a/2, a/2)）の後ろ、脚の面 z = a/2 と y = −a/2
                let h = 0.5 * a;
                let mut cuts = vec![
                    half([0.0, 1.0, -1.0], 0.0),
                    half([0.0, 0.0, 1.0], h),
                    half([0.0, -1.0, 0.0], h),
                ];
                cuts.extend(ends);
                (cuts, Vec::new())
            }
        }
    }

    /// 立体の内側の条件（ブロックの座標: 形の回し・ずらしを当てたもの）
    fn block_cuts(&self) -> Vec<crate::solid::Cut> {
        let (rz, off) = self.shape();
        self.outline_shape()
            .0
            .iter()
            .map(|c| c.placed(off, &rz))
            .collect()
    }

    /// 描く形（ブロックの座標の凸な立体の頂点とガラスの並び）: 中実と斜面の鏡は立体 1 つ、ほかの中空は反射面ごとの板
    /// （厚さは寸法の 1/20、光の来ない側へ）
    fn drawn_pieces(&self) -> Vec<(Vec<V3>, String, &'static str)> {
        let cuts = self.block_cuts();
        let size = self.size.max(self.len());
        let all = crate::solid::solid_vertices(&cuts, size);
        if self.solid() {
            return vec![(all, self.glass.clone(), "")];
        }
        // 斜面の鏡は光の入らない立体 1 つ（鏡の色で描く）
        if self.kind == PrismKind::HypotenuseMirror {
            return vec![(all, String::new(), "")];
        }
        let c = scale(
            all.iter().fold([0.0; 3], |a, &p| add(a, p)),
            1.0 / all.len().max(1) as f64,
        );
        let th = size / 20.0;
        self.faces()
            .1
            .into_iter()
            .filter_map(|f| {
                let n = col(&f.r, 2);
                let poly = crate::solid::plane_polygon(&cuts, f.o, n, size);
                if poly.len() < 3 {
                    return None;
                }
                // 光の来る側（立体の内側の中心の側）の逆へ厚さを付ける
                let out = if dot(n, sub(f.o, c)) >= 0.0 { th } else { -th };
                let mut pts = poly.clone();
                pts.extend(poly.iter().map(|&p| add(p, scale(n, out))));
                Some((pts, String::new(), f.name))
            })
            .collect()
    }

    /// 置いた形（大域の座標 placed）の本当の形
    fn outline(&self, placed: &(V3, M3)) -> crate::solid::Outline {
        let (rz, off) = self.shape();
        // 形の座標 → 大域: o + m p
        let m = mm(&placed.1, &rz);
        let o = add(placed.0, mv(&placed.1, off));
        let (cuts, sides) = self.outline_shape();
        crate::solid::Outline {
            cuts: cuts.iter().map(|c| c.placed(o, &m)).collect(),
            sides: sides
                .into_iter()
                .map(|x| crate::solid::Side {
                    o: add(o, mv(&m, x.o)),
                    r: mm(&m, &x.r),
                    ..x
                })
                .collect(),
            glass: if self.solid() {
                self.glass.clone()
            } else {
                String::new()
            },
            size: self.size.max(self.len()),
        }
    }

    /// 順 order で通る面と作用の並び
    fn seq<'f>(
        &self,
        through: &'f [Face],
        mirrors: &'f [Face],
        order: &[usize],
    ) -> Vec<(&'f Face, Act)> {
        let mut v = Vec::new();
        let solid = self.solid();
        if solid {
            v.push((&through[0], Act::Enter));
        }
        for &k in order {
            v.push((&mirrors[k], if solid { Act::Inner } else { Act::Mirror }));
        }
        if solid {
            v.push((through.last().expect("a solid prism has faces"), Act::Leave));
        }
        v
    }
}

/// 光線（点 p、単位の向き d）が面 f（大域の o・r）の平面に当たる点。平面と平行なら None、後ろなら None（back なら後ろでも当てる）
fn hit(p: V3, d: V3, o: V3, r: &M3, back: bool) -> Option<V3> {
    let n = col(r, 2);
    let dn = dot(d, n);
    if dn.abs() < 1e-15 {
        return None;
    }
    let t = dot(sub(o, p), n) / dn;
    (back || t > -1e-12).then(|| add(p, scale(d, t)))
}

/// 局所の点 q が開口の中か（縁の余裕 tol）
fn inside(ap: &Aperture, q: V3, tol: f64) -> bool {
    match *ap {
        Aperture::Rect { hx, hy, dx, dy } => {
            (q[0] - dx).abs() <= hx + tol && (q[1] - dy).abs() <= hy + tol
        }
        Aperture::Circular { max, dx, dy, .. } => (q[0] - dx).hypot(q[1] - dy) <= max + tol,
        _ => true,
    }
}

/// 屈折（屈折率 n1 → n2、法線 nv の向きは問わない）。全反射なら None
fn refract(d: V3, nv: V3, n1: f64, n2: f64) -> Option<V3> {
    let n = if dot(d, nv) < 0.0 {
        scale(nv, -1.0)
    } else {
        nv
    };
    let mu = n1 / n2;
    let c = dot(d, n);
    let k = 1.0 - mu * mu * (1.0 - c * c);
    if k < 0.0 {
        return None;
    }
    Some(normalize(add(scale(d, mu), scale(n, k.sqrt() - mu * c))))
}

fn reflect(d: V3, nv: V3) -> V3 {
    sub(d, scale(nv, 2.0 * dot(d, nv)))
}

/// 大域に置いた面
fn to_global(f: &Face, s: &(V3, M3)) -> (V3, M3) {
    (add(s.0, mv(&s.1, f.o)), mm(&s.1, &f.r))
}

/// 光線 (p, d) を並び seq でたどる。clip なら面の開口の外で None。最後の点と向き。最初の面（入口）は p の手前でも
/// 当てる（`rotate` と `offset` を両方書いた中実の形は、傾いた入口の面が光軸を切る点が基準の点の手前に来る向きがある）
fn walk(
    seq: &[(&Face, Act)],
    s: &(V3, M3),
    mut p: V3,
    mut d: V3,
    n: f64,
    clip: Option<f64>,
) -> Option<(V3, V3)> {
    for (i, (f, act)) in seq.iter().enumerate() {
        let (o, r) = to_global(f, s);
        p = hit(p, d, o, &r, i == 0 && matches!(act, Act::Enter))?;
        if let Some(tol) = clip {
            if !inside(&f.ap, mtv(&r, sub(p, o)), tol) {
                return None;
            }
        }
        let nv = col(&r, 2);
        d = match act {
            Act::Enter => refract(d, nv, 1.0, n)?,
            Act::Leave => refract(d, nv, n, 1.0)?,
            Act::Inner | Act::Mirror => reflect(d, nv),
        };
    }
    Some((p, d))
}

/// 展開の中のプリズム（[`Ctx::prisms`]）
#[derive(Default)]
pub(crate) struct Prisms {
    /// 通ったプリズム（鍵ごと、[`Ctx::block_key`]）
    pub(crate) passes: std::collections::HashMap<String, PrismPass>,
    /// 順次の面の並びでは形の決まらない立体の描く形（系の `solids`）
    pub(crate) drawn: Vec<lensbench_core::mech::DrawnSolid>,
    /// 順によらない直交する鏡の組（系の `mirror_sets`）。通り方ごとに 1 組
    pub(crate) sets: Vec<Vec<usize>>,
    /// 光軸がプリズムに入る点・出る点（系の `ports`）
    pub(crate) ports: Vec<lensbench_core::mech::Port>,
    /// OFF のプリズムの id（それを指す `pass` は素通り）
    pub(crate) off: std::collections::HashSet<String>,
    /// 六角柱の BS の描く形（[`Prisms::drawn`] の番号、BS の鍵ごと）。最初に通ったときに作り、ほかの通り方は面を足す
    pub(crate) bs_drawn: std::collections::HashMap<String, Vec<usize>>,
}

/// 展開中のプリズム（復路で同じ面をたどる）
#[derive(Clone)]
pub(crate) struct PrismPass {
    /// 置いた面の座標（ずれを当てた形、大域）
    placed: (V3, M3),
    /// ブロックの基準の座標（ずれの無い形、大域。z は入る光の向き）
    nominal: (V3, M3),
    /// 光軸をたどり始める座標（往路の 1 回目は nominal、`pass` は通る前の今の座標。z が入る光の向き）
    axis: (V3, M3),
    order: Vec<usize>,
    spec: PrismSpec,
    id: String,
    /// もう 1 度通る（`pass`）か
    revisit: bool,
    /// 描く形（[`Prisms::drawn`] の番号）。往路の 1 回目が作り、ほかの通り方は面を足す
    drawn: Vec<usize>,
    /// 立体の形。どの通り方の面にも同じ `Arc` を持たせる（保持する部品が、同じ立体の面を引く。[`crate::held`]）
    outline: std::sync::Arc<crate::solid::Outline>,
}

impl Ctx<'_, '_> {
    /// ガラスの主波長の屈折率（系と同じ温度・気圧で。光軸をたどるときだけ。見つからなければ 1.5）
    fn prism_index(&self, glass: &str) -> f64 {
        if glass.is_empty() {
            return 1.0;
        }
        let (wl, t, p, adjust) = self.axis_wave;
        self.glasses
            .get(&glass.to_ascii_uppercase())
            .or_else(|| self.glasses.get(glass))
            .map(|g| g.index(wl, t, p, adjust))
            .filter(|n| n.is_finite() && *n > 1.0)
            .unwrap_or(1.5)
    }

    /// 往路でプリズムを通る
    pub(crate) fn prism_forward(
        &mut self,
        key: String,
        id: &str,
        spec: &PrismSpec,
        place: &Place,
    ) -> lensbench_core::Result<()> {
        spec.check(id)?;
        if !place.on {
            if !id.is_empty() {
                self.prisms.off.insert(id.to_string());
            }
            return Ok(());
        }
        // 光軸がプリズムで曲がると、残す空気の長さが決まらない
        if self.kept.measuring > 0 {
            return Err("a block with a prism can't be 'kept as air'".into());
        }
        if self.sf.is_empty() {
            self.put(crate::cb([0.0; 5], 0, 0.0));
        }
        let (o, r) = self.current_frame();
        let r = if self.parity < 0.0 {
            mm(&r, &crate::splitter::Y180)
        } else {
            r
        };
        let nominal = (o, r);
        let [dx, dy] = place.decenter;
        let [tx, ty, tz] = place.tilt;
        let placed = apply_cb(
            o,
            r,
            &Tilt {
                d: [dx, dy, tx, ty, tz],
                order: 0,
            },
        );
        let name = if id.is_empty() { "prism" } else { id };
        let order = self.prism_order(spec, name, &placed, (o, col(&r, 2)))?;
        let mut pass = PrismPass {
            placed,
            nominal,
            axis: nominal,
            order,
            spec: spec.clone(),
            id: id.to_string(),
            revisit: false,
            drawn: Vec::new(),
            outline: std::sync::Arc::new(spec.outline(&placed)),
        };
        pass.drawn = self.prism_faces(&pass, false)?;
        self.prisms.passes.insert(key, pass);
        Ok(())
    }

    /// 反射面の順: 書いた順か、光軸 (o, d)（ずれを当てた形 placed で）が面の中を通る最初の順
    fn prism_order(
        &self,
        spec: &PrismSpec,
        name: &str,
        placed: &(V3, M3),
        (o, d0): (V3, V3),
    ) -> lensbench_core::Result<Vec<usize>> {
        let (through, mirrors) = spec.faces();
        if let Some(v) = spec
            .order_list()
            .map_err(|why| format!("prism {name}: {why}"))?
        {
            self.entrance_room(spec, name, placed, (o, d0), &v)?;
            return Ok(v);
        }
        let n = self.prism_index(&spec.glass);
        let tol = EDGE_TOL * spec.size;
        let hits: Vec<Vec<usize>> = spec
            .orders()
            .into_iter()
            .filter(|ord| {
                let seq = spec.seq(&through, &mirrors, ord);
                walk(&seq, placed, o, d0, n, Some(tol)).is_some()
            })
            .collect();
        if hits.len() > 1 && !spec.ordered() {
            // ナイフエッジの稜に当たる: どちらの面かで向きが変わる
            return Err(format!(
                "prism {name}: the optical axis hits the edge (move it with offset or write order)"
            )
            .into());
        }
        let ord = hits.into_iter().next().ok_or_else(|| {
            format!(
                "prism {name}: the optical axis misses the faces (move it with offset or write order)"
            )
        })?;
        self.entrance_room(spec, name, placed, (o, d0), &ord)?;
        Ok(ord)
    }

    /// 入口の面が光軸を切る点が、今の位置 o より前の面より手前に来ないか（`rotate` と `offset` を両方書いた中実の形は
    /// 入口が o の手前に来ることがある。前の面との空気より手前なら、前の面と重なるので誤り）
    fn entrance_room(
        &self,
        spec: &PrismSpec,
        name: &str,
        placed: &(V3, M3),
        (o, d0): (V3, V3),
        ord: &[usize],
    ) -> lensbench_core::Result<()> {
        let (through, mirrors) = spec.faces();
        let seq = spec.seq(&through, &mirrors, ord);
        let Some((f, Act::Enter)) = seq.first() else {
            return Ok(());
        };
        let (fo, fr) = to_global(f, placed);
        let Some(p) = hit(o, d0, fo, &fr, true) else {
            return Ok(());
        };
        let back = -dot(sub(p, o), d0);
        // 前の面からの空気: 最後の面の厚さ（座標ブレークは、その前の面の厚さも足す）
        let mut room = 0.0;
        for x in self.sf.iter().rev() {
            room += x.t;
            if !matches!(x.form, lensbench_core::surface::Form::CoordBrk { .. }) {
                break;
            }
        }
        // 厚さの符号は、鏡が奇数枚の後では光の進む向きと逆
        let room = room * self.parity;
        if back > room + 1e-9 {
            return Err(format!(
                "prism {name}: the entrance face comes {back:.4} mm before the start of the block, past the surface before it ({room:.4} mm of air): lengthen the air before the prism or change offset or rotate"
            )
            .into());
        }
        Ok(())
    }

    /// 前に置いたプリズム `prism`（id）をもう 1 度通る（`pass` のブロック）
    pub(crate) fn prism_pass(
        &mut self,
        key: String,
        prism: &str,
        order: &str,
    ) -> lensbench_core::Result<()> {
        if self.prisms.off.contains(prism) {
            return Ok(());
        }
        let Some(base) = self
            .prisms
            .passes
            .values()
            .find(|p| !p.revisit && !p.id.is_empty() && p.id == prism)
            .cloned()
        else {
            return Err(format!(
                "pass: no prism {prism} before it (write the prism block with id {prism} first)"
            )
            .into());
        };
        if self.sf.is_empty() {
            self.put(crate::cb([0.0; 5], 0, 0.0));
        }
        let (o, r) = self.current_frame();
        let r = if self.parity < 0.0 {
            mm(&r, &crate::splitter::Y180)
        } else {
            r
        };
        let mut spec = base.spec.clone();
        spec.order = order.to_string();
        let order = self.prism_order(&spec, prism, &base.placed, (o, col(&r, 2)))?;
        let pass = PrismPass {
            axis: (o, r),
            order,
            spec,
            revisit: true,
            ..base
        };
        self.prism_faces(&pass, false)?;
        self.prisms.passes.insert(key, pass);
        Ok(())
    }

    /// 復路でプリズムを通る（往路の面を逆の順に）
    /// もう 1 度通る（`pass`）の復路。指すプリズムが OFF なら素通り
    pub(crate) fn pass_back(&mut self, key: String, prism: &str) -> lensbench_core::Result<()> {
        let on = !self.prisms.off.contains(prism);
        self.prism_back(key, on)
    }

    pub(crate) fn prism_back(&mut self, key: String, on: bool) -> lensbench_core::Result<()> {
        if !on {
            return Ok(());
        }
        let Some(pass) = self.prisms.passes.get(&key).cloned() else {
            return Err("prism: not passed on the way out".into());
        };
        self.prism_faces(&pass, true).map(|_| ())
    }

    /// 面を足して、出口の座標へ移す（back なら逆の順で、入口へ）。往路の 1 回目なら描く形を作ってその番号を返す
    /// （ほかの通り方は、1 回目の描く形に足した面を入れる）
    fn prism_faces(&mut self, pass: &PrismPass, back: bool) -> lensbench_core::Result<Vec<usize>> {
        let sp = &pass.spec;
        let (through, mirrors) = sp.faces();
        let mut seq = sp.seq(&through, &mirrors, &pass.order);
        // 後ろのブロックの光軸: ずれの無い形で光軸をたどる（反射面は切らない）
        let (o0, r0) = pass.axis;
        let d0 = col(&r0, 2);
        let mut m = lensbench_core::math::I3;
        for (f, act) in &seq {
            if matches!(act, Act::Inner | Act::Mirror) {
                m = mm(&householder(col(&to_global(f, &pass.nominal).1, 2)), &m);
            }
        }
        let n = self.prism_index(&sp.glass);
        let tol = Some(EDGE_TOL * sp.size);
        let (pe, de) = walk(&seq, &pass.nominal, o0, d0, n, None)
            .or_else(|| {
                // 偏心・傾きで反射面の順が変わる置き方: コーナーキューブは 3 面が直交して出射が順によらないので、
                // ずれの無い形で届く順でたどる。ほかの形は面が替わると出射が変わるので誤りのまま
                if sp.kind != PrismKind::CornerCube {
                    return None;
                }
                walk(&seq, &pass.placed, o0, d0, n, tol)?;
                sp.orders().iter().find_map(|ord| {
                    let seq = sp.seq(&through, &mirrors, ord);
                    walk(&seq, &pass.nominal, o0, d0, n, None)
                })
            })
        .ok_or_else(|| -> lensbench_core::Error {
            // 書いた順は、回した中実の形では屈折した光軸が届かないことがある（順を書かなければ届く順を選ぶ）
            if sp.order.is_empty() {
                "prism: the optical axis does not reach the faces of the shape without decenter and tilt (move it with offset or change decenter and tilt)".into()
            } else {
                let name = if pass.id.is_empty() { "prism" } else { &pass.id };
                let order = &sp.order;
                format!(
                    "prism {name}: the optical axis does not reach the faces in the order {order} (leave order out to take the order the axis meets)"
                )
                .into()
            }
        })?;
        if back {
            seq.reverse();
            for x in &mut seq {
                x.1 = match x.1 {
                    Act::Enter => Act::Leave,
                    Act::Leave => Act::Enter,
                    a => a,
                };
            }
        }
        let glass = sp.glass.clone();
        // 描く形は往路だけ（最初の面の局所座標で、面の番号は系の番号: 展開の面の前に物体面が入る）
        let first = self.sf.len();
        let mut first_frame: Option<((V3, M3), usize)> = None;
        let mut last_frame = None;
        let free = !sp.clip && sp.ordered();
        let mut set = Vec::new();
        for (f, act) in &seq {
            let (o, r) = to_global(f, &pass.placed);
            if *act == Act::Leave {
                self.leave(o, r);
            } else {
                self.goto(o, r);
            }
            let refl = matches!(act, Act::Inner | Act::Mirror);
            let mut s = Surface {
                ap: if refl && !sp.clip && sp.ordered() {
                    Aperture::None
                } else {
                    f.ap
                },
                semi: f.semi,
                coat: sp.coat_of(f.name, refl),
                comment: format!(
                    "{} {}",
                    if pass.id.is_empty() {
                        "prism"
                    } else {
                        &pass.id
                    },
                    f.name
                ),
                ..Default::default()
            };
            match act {
                Act::Enter => s.mat = Material::parse(&glass),
                Act::Leave => s.mat = Material::parse("AIR"),
                Act::Inner => {
                    s.mat = Material::Mirror;
                    s.reflect = Some(Reflect {
                        mat: "AIR".into(),
                        n: Vec::new(),
                    });
                }
                Act::Mirror => s.mat = Material::Mirror,
            }
            if refl {
                self.parity = -self.parity;
            }
            last_frame = Some(self.current_frame());
            if first_frame.is_none() {
                first_frame = last_frame.map(|f| (f, self.sf.len() + 1));
            }
            self.put(s);
            if refl && free {
                set.push(self.sf.len());
            }
            if let Some(m) = self.map.last_mut() {
                m.outline = Some(pass.outline.clone());
            }
        }
        if set.len() > 1 {
            self.prisms.sets.push(set);
        }
        // 光軸が入る点・出る点（寸法線の端）: 往路は基準の点と出口の原点、復路は逆
        let returns = dot(de, d0) < -0.5;
        let origin = if returns {
            hit(pe, de, o0, &r0, false).unwrap_or(pe)
        } else {
            pe
        };
        if let (Some(((fo, fr), j0)), Some((lo, lr))) = (first_frame, last_frame) {
            let (pin, pout) = if back { (origin, o0) } else { (o0, origin) };
            let local = |o: V3, r: &M3, p: V3| mtv(r, sub(p, o));
            self.prisms.ports.push(lensbench_core::mech::Port {
                surface: j0,
                at: local(fo, &fr, pin),
                out: false,
            });
            self.prisms.ports.push(lensbench_core::mech::Port {
                surface: self.sf.len(),
                at: local(lo, &lr, pout),
                out: true,
            });
        }
        let mut made = Vec::new();
        if back || pass.revisit {
            // 1 回目の描く形に、この通り方の面も入れる（玉・鏡の円板として描かない）
            let new: Vec<usize> = (first + 1..=self.sf.len()).collect();
            for &i in &pass.drawn {
                if let Some(d) = self.prisms.drawn.get_mut(i) {
                    d.surfaces.extend(new.iter().copied());
                }
            }
        } else if let Some(((fo, fr), j0)) = first_frame {
            let surfaces: Vec<usize> = (first + 1..=self.sf.len()).collect();
            let (po_, pr_) = pass.placed;
            let name = if pass.id.is_empty() {
                "prism"
            } else {
                &pass.id
            };
            for (pts, glass, face) in sp.drawn_pieces() {
                // ブロック → 展開の大域 → 最初の面の局所
                let pts = pts
                    .iter()
                    .map(|&p| mtv(&fr, sub(add(po_, mv(&pr_, p)), fo)))
                    .collect();
                made.push(self.prisms.drawn.len());
                self.prisms.drawn.push(lensbench_core::mech::DrawnSolid {
                    name: if face.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name} {face}")
                    },
                    glass,
                    surface: j0,
                    surfaces: surfaces.clone(),
                    pts,
                });
            }
        }
        // 出口の座標（z が光の進む向き）
        let (po, pr) = if back {
            // 入口へ戻る: 入りの逆向き
            (o0, mm(&r0, &crate::splitter::Y180))
        } else {
            // 入りの座標の鏡像（反射が奇数なら x を返して回転に）。傾いた入口・出口の面で屈折して出口の向きが鏡像の z
            // とずれれば（`rotate` で回した中実の形）、z が出口の向きに乗るよう最小の回転で寄せる
            let mut pr = mm(&m, &r0);
            if det(&pr) < 0.0 {
                pr = mm(&pr, &[[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
            }
            (origin, mm(&turn_to(col(&pr, 2), de), &pr))
        };
        let pr = if self.parity < 0.0 {
            mm(&pr, &crate::splitter::Y180)
        } else {
            pr
        };
        self.leave(po, pr);
        Ok(made)
    }
}
