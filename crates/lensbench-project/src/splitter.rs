//! ビームスプリッター（`"type": "splitter"`）と経路（BS を通るたびの透過 T・反射 R の並び）。
//!
//! BS は 4 つの口（ポート）を持つ: A（入射）、B（A の透過）、C（A の反射）、D（C の反対、B から戻る光の反射）。
//! 透過は A↔B・C↔D、反射は A↔C・B↔D をつなぐ。BS の面（キューブの 4 面と斜面、平板の表裏、理想面）は
//! BS の座標（A から入る軸が +z、原点は A の面の中心・平板の表の頂点・理想面）に固定し、通る順に座標ブレークで
//! その位置へ移して足す。どの口から入っても面の位置は同じなので、往きと戻りで同じ面を通る。
//!
//! - 経路は BS を通る順の T・R の文字列（`TR` = 1 回目透過・2 回目反射）。足りない文字は BS の `arm`。
//! - 分岐 `t`・`r`・`d` は口 B・C・D から先のブロック（光の進む向きで書く）。分岐のある BS は並びの最後に置く。
//!   分岐のない BS は、後ろのブロックが 1 回目に出た口（B か C）の先に続く。
//! - 鏡の `back` で戻って BS に来たら、文字で口を選ぶ。A へ出ればさらに前のブロックを戻り、ほかの口へ出れば
//!   その口の分岐へ進む（分岐がなければ鏡の後のブロックへ続く）。
//! - 口の軸: 原点はキューブなら各面の中心、平板なら A・B は表の頂点と軸上で厚さだけ進んだ点（傾けた玉と同じ約束）、
//!   C・D は分ける面の頂点、理想面は面の上。向きは A の軸（B）と、分ける面で反射した向き（C）・その逆（D）。

use std::rc::Rc;
use std::sync::Arc;

use lensbench_core::math::{
    add, col, dot, mm, mtv, mv, rot, scale, sub, transpose, xyz_angles, I3, M3, V3,
};
use lensbench_core::surface::{Aperture, Material, Reflect, Surface, Tilt};
use lensbench_core::system::{apply_cb, step_frame};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Block, Ctx, OffMode, Place};

/// BS の形
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SplitForm {
    /// キューブ（2 つの直角プリズムを貼り合わせた形、斜面が 45°）
    #[default]
    Cube,
    /// 平板（表裏の 2 面、くさびも可）
    Plate,
    /// 厚さのない理想の面（空気中）
    Ideal,
    /// 六角柱のプリズム（2 つの台形のプリズムを貼り合わせた形）。入出力の 4 面は一辺 `size` の正方形、柱の高さも
    /// `size`。分ける面の傾き `angle` は 45° より大きく 90° より小さい 1 軸で、透過と反射の口までの長さが等しい
    /// （口 A から B までの長さは `size`·tan θ、反射の振れは 180° − 2θ）
    Hex,
}

/// カタログの BS（`source`）の展開に使う分ける面の傾き: 六角柱は品の傾きの大きさ（形）を、ブロックの傾き（使い方）の
/// 軸と符号で使う（ブロックが 1 軸の傾きでなければブロックのまま）。ほかの形はブロックの傾き
pub fn usage_angle(form: SplitForm, item: [f64; 2], block: [f64; 2]) -> [f64; 2] {
    let t = item[0].abs().max(item[1].abs());
    match (form, block) {
        (SplitForm::Hex, [x, 0.0]) if x != 0.0 => [t.copysign(x), 0.0],
        (SplitForm::Hex, [0.0, y]) if y != 0.0 => [0.0, t.copysign(y)],
        _ => block,
    }
}

/// 平板で分ける面
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SplitFace {
    #[default]
    Front,
    Back,
}

/// BS の外の面（光束の `turn` で折り返す面）: キューブは口の面 a〜d、平板は表・裏
#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BsFace {
    A,
    B,
    C,
    D,
    Front,
    Back,
}

impl BsFace {
    /// 膜の `faces` の鍵と同じ名前
    pub fn name(self) -> &'static str {
        match self {
            BsFace::A => "a",
            BsFace::B => "b",
            BsFace::C => "c",
            BsFace::D => "d",
            BsFace::Front => "front",
            BsFace::Back => "back",
        }
    }
}

/// 経路の既定（文字を指定しないとき）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Arm {
    #[default]
    T,
    R,
}

/// 理想の偏光ビームスプリッター（強度の透過率。反射は 1 − T）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct PbsSpec {
    /// p 偏光の強度の透過率（省略は 1）
    #[serde(default = "one_f")]
    pub tp: f64,
    /// s 偏光の強度の透過率（省略は 0）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub ts: f64,
}

fn one_f() -> f64 {
    1.0
}

/// 大域の座標での置き方（BS・玉・鏡・機構部品の `at`）。大域の座標は最初のブロックの頂点が原点で、z が最初の光軸の向き
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct At {
    /// 原点 [mm]（BS は口 A の軸の原点）
    pub o: [f64; 3],
    /// 軸（BS は口 A の軸で、入る光の向きが z）の傾き x・y・z [deg]（大域の軸から x → y → z の順に回す）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub tilt: [f64; 3],
}

impl At {
    /// 軸の座標（大域）
    pub(crate) fn frame(&self) -> (V3, M3) {
        let [tx, ty, tz] = self.tilt;
        apply_cb(
            self.o,
            I3,
            &Tilt {
                d: [0.0, 0.0, tx, ty, tz],
                order: 0,
            },
        )
    }
}

pub(crate) fn default_angle() -> [f64; 2] {
    [45.0, 0.0]
}

/// BS の口の先のブロック（口の名前は合流の `port` と同じ）
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ports {
    /// 口 B（透過）の先
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub b: Vec<Block>,
    /// 口 C（反射）の先
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub c: Vec<Block>,
    /// 口 D（B から戻る光の反射）の先
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub d: Vec<Block>,
}

impl Ports {
    pub fn is_empty(&self) -> bool {
        self.b.is_empty() && self.c.is_empty() && self.d.is_empty()
    }
}

/// splitter ブロックの中身（[`Block::Splitter`]）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct SplitterSpec {
    /// 形: キューブ（`cube`、既定）・平板（`plate`）・厚さのない理想の面（`ideal`）・六角柱（`hex`）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub form: SplitForm,
    /// キューブの一辺・六角柱の入出力の面の一辺 [mm]
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub size: f64,
    /// 平板の中心の厚さ [mm]（表の法線の向き）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub thickness: f64,
    /// キューブ・平板・六角柱のガラス
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub glass: String,
    /// 平板・理想面の半径 [mm]（0 なら切らない）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub semi: f64,
    /// 平板のくさび: 裏面を表面に対して傾ける角 x・y [deg]（裏面の頂点のまわり）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub wedge: [f64; 2],
    /// 平板で分ける面（front: 表、back: 裏）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub split_face: SplitFace,
    /// 分ける面の傾き x・y [deg]（鏡の tilt と同じ約束）。キューブは ±45 の一方だけ、六角柱は 45 より大きく 90 より小さい一方だけ
    #[serde(default = "default_angle")]
    pub angle: [f64; 2],
    /// 分岐比（偏光によらない理想膜の強度の透過率）。ratio・coat・pbs のどれもなければ 0.5
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
    /// 分ける面の膜（膜ファイル・LBCM の名前）。空の字は、膜にすると決めて名前がまだ無いもの（分岐比で計算する）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coat: Option<String>,
    /// 理想の偏光ビームスプリッター
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pbs: Option<PbsSpec>,
    /// 分ける面以外の面の膜の既定（空なら膜なし）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ar: String,
    /// 面ごとの膜（キューブは a・b・c・d、平板は front・back。分ける面には付けない）
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub faces: std::collections::BTreeMap<String, String>,
    /// 経路の文字がないときに選ぶ口
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub arm: Arm,
    /// 口 B・C・D の先のブロック（分岐）
    #[serde(default, skip_serializing_if = "Ports::is_empty")]
    pub ports: Ports,
    /// 大域の座標に置く（省くと、ブロックの並びで前のブロックの後に置く）。前のブロックから BS の口 A までは
    /// 座標ブレークで移す（前の air の長さは位置に効かない）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<At>,
}

pub(crate) const A: usize = 0;
pub(crate) const B: usize = 1;
const TPAIR: [usize; 4] = [1, 0, 3, 2];
const RPAIR: [usize; 4] = [2, 3, 0, 1];
/// z を逆に（y のまわりに 180°）
pub(crate) const Y180: M3 = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
const MAX_PASSES: usize = 64;

/// 経路の一覧（[`paths`]）に入れる輪の周回の数。同じ経路で一度通った BS へ合流で戻る（リング: サニャック・リング
/// 共振器）たびに 1 周と数え、これを超える経路は一覧に入れない（周回は限りなく続きうるので）。光束に書く経路は
/// これより多く回ってもよい（BS を通る回数の上限 MAX_PASSES まで）
pub const RING_TRIPS: usize = 3;

/// 口へ入る光束の向きと口の内向きの軸の内積（余弦）の下限。これより口の面に沿う光束は口へ入らないとする
const HEAD_INTO_MIN: f64 = 1e-6;

/// 面での作用
enum Act {
    /// 透過して媒質へ（"AIR" かガラス）
    T(String),
    /// 反射（反対側の媒質）
    R(String),
}

/// 面の位置（BS の座標）・開口・膜・半径
struct Face {
    o: V3,
    r: M3,
    ap: Aperture,
    coat: String,
    semi: f64,
}

impl SplitterSpec {
    pub(crate) fn branch(&self, port: usize) -> &[Block] {
        match port {
            1 => &self.ports.b,
            2 => &self.ports.c,
            3 => &self.ports.d,
            _ => &[],
        }
    }
    pub(crate) fn has_branches(&self) -> bool {
        !(self.ports.b.is_empty() && self.ports.c.is_empty() && self.ports.d.is_empty())
    }

    /// 分ける面の膜の名前
    fn split_coat(&self) -> lensbench_core::Result<String> {
        let coat = self.coat.as_ref().filter(|c| !c.is_empty());
        let n = self.ratio.is_some() as u8 + coat.is_some() as u8 + self.pbs.is_some() as u8;
        if n > 1 {
            return Err("exactly one of ratio, coat and pbs".into());
        }
        if let Some(p) = &self.pbs {
            return Ok(format!("I.s={},p={}", p.ts, p.tp));
        }
        if let Some(c) = coat {
            return Ok(c.clone());
        }
        let t = self.ratio.unwrap_or(0.5);
        Ok(format!("I.s={t},p={t}"))
    }

    fn face_coat(&self, name: &str) -> String {
        self.faces
            .get(name)
            .cloned()
            .unwrap_or_else(|| self.ar.clone())
    }

    /// 分ける面の傾き R(θ) = Rx(tx) Ry(ty)
    fn tilt(&self) -> M3 {
        mm(&rot(0, self.angle[0]), &rot(1, self.angle[1]))
    }

    /// B の口までの軸上の長さ（OFF で空気に残す長さ）
    pub fn length(&self) -> f64 {
        match self.form {
            SplitForm::Cube => self.size,
            SplitForm::Hex => hex::length(self),
            SplitForm::Plate => self.thickness,
            SplitForm::Ideal => 0.0,
        }
    }

    pub(crate) fn check(&self, id: &str) -> lensbench_core::Result<()> {
        let e = |m: &str| Err(lensbench_core::Error::Invalid(format!("BS {id}: {m}")));
        if id.is_empty() {
            return Err("a BS (splitter) needs an id".into());
        }
        self.split_coat().map_err(|m| format!("BS {id}: {m}"))?;
        if let Some(t) = self.ratio {
            if !(0.0..=1.0).contains(&t) {
                return e("ratio must be 0 to 1");
            }
        }
        if let Some(p) = &self.pbs {
            if !(0.0..=1.0).contains(&p.tp) || !(0.0..=1.0).contains(&p.ts) {
                return e("pbs tp and ts must be 0 to 1");
            }
        }
        let names: &[&str] = match self.form {
            SplitForm::Cube | SplitForm::Hex => &["a", "b", "c", "d"],
            SplitForm::Plate => match self.split_face {
                SplitFace::Front => &["back"],
                SplitFace::Back => &["front"],
            },
            SplitForm::Ideal => &[],
        };
        if let Some(k) = self.faces.keys().find(|k| !names.contains(&k.as_str())) {
            return e(&format!(
                "no {k} in faces (faces that can take a coating: {})",
                if names.is_empty() {
                    "none".to_string()
                } else {
                    names.join(", ")
                }
            ));
        }
        match self.form {
            SplitForm::Cube => {
                let [tx, ty] = self.angle;
                let ok = (tx.abs() == 45.0 && ty == 0.0) || (ty.abs() == 45.0 && tx == 0.0);
                if !ok {
                    return e("cube angle must be [±45, 0] or [0, ±45]");
                }
                if self.size.is_nan() || self.size <= 0.0 {
                    return e("a cube needs size (the edge length)");
                }
                if self.glass.is_empty() {
                    return e("a cube needs glass");
                }
            }
            SplitForm::Hex => hex::check(self).or_else(|m| e(&m))?,
            SplitForm::Plate => {
                if self.thickness.is_nan() || self.thickness <= 0.0 {
                    return e("a plate needs thickness");
                }
                if self.glass.is_empty() {
                    return e("a plate needs glass");
                }
            }
            SplitForm::Ideal => {}
        }
        Ok(())
    }

    /// 反射した軸の座標（C・D の口の面の向き）: 鏡の折り曲げ（傾き R の座標ブレークの後に、同じ角で回す順を逆にした
    /// 座標ブレーク）と同じ R·Ry(ty)·Rx(tx)。z は −dC。1 軸の傾きでは R·R と同じ
    fn fold(&self) -> M3 {
        mm(
            &self.tilt(),
            &mm(&rot(1, self.angle[1]), &rot(0, self.angle[0])),
        )
    }

    /// 分ける面（BS の座標）: (法線, A の口の頂点から分ける面までの軸上の長さ)。光軸を折る機構部品を素通りの光路に
    /// 置くとき、横の口の向きを決める（[`crate::fold_mech`]。斜めの面の無いキューブだけが使う。平板は裏で分けても、
    /// 反射の光路の光軸は表の頂点で折れる）
    pub(crate) fn split_plane(&self) -> (V3, f64) {
        let depth = match self.form {
            SplitForm::Cube | SplitForm::Hex => self.length() / 2.0,
            _ => 0.0,
        };
        (self.dirs().0, depth)
    }

    /// 分ける面の法線（BS の座標）と、A から入る軸の反射の向き dC
    fn dirs(&self) -> (V3, V3) {
        let n = col(&self.tilt(), 2);
        let ez = [0.0, 0.0, 1.0];
        (n, sub(ez, scale(n, 2.0 * n[2])))
    }

    fn faces(&self) -> Vec<Face> {
        let r = self.tilt();
        let r2 = self.fold();
        let (n, dc) = self.dirs();
        match self.form {
            SplitForm::Cube | SplitForm::Hex => {
                // 口 A から B までの長さ l（キューブは一辺）。中心から 4 つの口の面までの光路はどれも l / 2
                let (a, l) = (self.size, self.length());
                let h = 0.5 * a;
                let hl = 0.5 * l;
                let c = [0.0, 0.0, hl];
                let sq = Aperture::Rect {
                    hx: h,
                    hy: h,
                    dx: 0.0,
                    dy: 0.0,
                };
                let semi = h * std::f64::consts::SQRT_2;
                // 分ける面の長い向きの半分（キューブは semi）
                let long = 0.5 * a.hypot(l);
                let f = |o: V3, r: M3, name: &str| Face {
                    o,
                    r,
                    ap: sq,
                    coat: self.face_coat(name),
                    semi,
                };
                let (hx, hy) = if self.angle[0] != 0.0 {
                    (h, long)
                } else {
                    (long, h)
                };
                vec![
                    f([0.0; 3], I3, "a"),
                    f([0.0, 0.0, l], I3, "b"),
                    f(add(c, scale(dc, hl)), r2, "c"),
                    f(add(c, scale(dc, -hl)), r2, "d"),
                    Face {
                        o: c,
                        r,
                        ap: Aperture::Rect {
                            hx,
                            hy,
                            dx: 0.0,
                            dy: 0.0,
                        },
                        coat: String::new(),
                        semi: hx.max(hy),
                    },
                ]
            }
            SplitForm::Plate => {
                let ap = if self.semi > 0.0 {
                    Aperture::Circular {
                        min: 0.0,
                        max: self.semi,
                        dx: 0.0,
                        dy: 0.0,
                        hdx: 0.0,
                        hdy: 0.0,
                    }
                } else {
                    Aperture::None
                };
                let rk = mm(&mm(&r, &rot(0, self.wedge[0])), &rot(1, self.wedge[1]));
                vec![
                    Face {
                        o: [0.0; 3],
                        r,
                        ap,
                        coat: self.face_coat("front"),
                        semi: self.semi,
                    },
                    Face {
                        o: scale(n, self.thickness),
                        r: rk,
                        ap,
                        coat: self.face_coat("back"),
                        semi: self.semi,
                    },
                ]
            }
            SplitForm::Ideal => vec![Face {
                o: [0.0; 3],
                r,
                ap: if self.semi > 0.0 {
                    Aperture::Circular {
                        min: 0.0,
                        max: self.semi,
                        dx: 0.0,
                        dy: 0.0,
                        hdx: 0.0,
                        hdy: 0.0,
                    }
                } else {
                    Aperture::None
                },
                coat: String::new(),
                semi: self.semi,
            }],
        }
    }

    /// 光束の `turn` で折り返せる面（分けない面。理想面は無し）
    pub fn turn_faces(&self) -> Vec<BsFace> {
        let n = match self.form {
            SplitForm::Cube | SplitForm::Hex => 4,
            SplitForm::Plate => 2,
            SplitForm::Ideal => 0,
        };
        (0..n).filter_map(|k| self.face_name(k)).collect()
    }

    /// 面の番号（[`Self::faces`]）の外の面の名前（分ける面・理想面は None）
    fn face_name(&self, k: usize) -> Option<BsFace> {
        match (self.form, k) {
            _ if k == self.split_index() => None,
            (SplitForm::Cube | SplitForm::Hex, 0) => Some(BsFace::A),
            (SplitForm::Cube | SplitForm::Hex, 1) => Some(BsFace::B),
            (SplitForm::Cube | SplitForm::Hex, 2) => Some(BsFace::C),
            (SplitForm::Cube | SplitForm::Hex, 3) => Some(BsFace::D),
            (SplitForm::Plate, 0) => Some(BsFace::Front),
            (SplitForm::Plate, 1) => Some(BsFace::Back),
            _ => None,
        }
    }

    /// 分ける面の番号
    fn split_index(&self) -> usize {
        match (self.form, self.split_face) {
            (SplitForm::Cube | SplitForm::Hex, _) => 4,
            (SplitForm::Plate, SplitFace::Front) => 0,
            (SplitForm::Plate, SplitFace::Back) => 1,
            (SplitForm::Ideal, _) => 0,
        }
    }

    /// 口 p から入って t（透過）か反射で通る面と作用の列、出る口
    fn seq(&self, p: usize, t: bool) -> (Vec<(usize, Act)>, usize) {
        let out = if t { TPAIR[p] } else { RPAIR[p] };
        let g = || self.glass.clone();
        let air = || "AIR".to_string();
        let v = match self.form {
            SplitForm::Cube | SplitForm::Hex => vec![
                (p, Act::T(g())),
                (4, if t { Act::T(g()) } else { Act::R(g()) }),
                (out, Act::T(air())),
            ],
            SplitForm::Ideal => vec![(0, if t { Act::T(air()) } else { Act::R(air()) })],
            SplitForm::Plate => {
                // 表の側の口は A・C、裏の側は B・D
                let front_side = p == 0 || p == 2;
                let (s, o) = match self.split_face {
                    SplitFace::Front => (0, 1),
                    SplitFace::Back => (1, 0),
                };
                // 分ける面の側から入るか
                let on_split_side = front_side == (s == 0);
                if on_split_side {
                    if t {
                        vec![(s, Act::T(g())), (o, Act::T(air()))]
                    } else {
                        vec![(s, Act::R(g()))]
                    }
                } else if t {
                    vec![(o, Act::T(g())), (s, Act::T(air()))]
                } else {
                    vec![(o, Act::T(g())), (s, Act::R(air())), (o, Act::T(air()))]
                }
            }
        };
        (v, out)
    }

    /// 口 p の軸（原点、z が外向きの回転）
    fn port(&self, p: usize) -> (V3, M3) {
        let r2 = self.fold();
        let (n, dc) = self.dirs();
        let (oc, od) = match self.form {
            SplitForm::Cube | SplitForm::Hex => {
                let h = 0.5 * self.length();
                let c = [0.0, 0.0, h];
                (add(c, scale(dc, h)), add(c, scale(dc, -h)))
            }
            SplitForm::Plate => {
                let v = match self.split_face {
                    SplitFace::Front => [0.0; 3],
                    SplitFace::Back => scale(n, self.thickness),
                };
                (v, v)
            }
            SplitForm::Ideal => ([0.0; 3], [0.0; 3]),
        };
        match p {
            0 => ([0.0; 3], Y180),
            1 => ([0.0, 0.0, self.length()], I3),
            2 => (oc, mm(&r2, &Y180)),
            _ => (od, r2),
        }
    }
}

/// 展開した系の BS の面の、BS の中での名前（[`crate::expand::SurfOrigin::bs`]）。道（透過・反射、入る口）が違っても
/// 同じ面は同じ名前になる
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BsAt {
    /// BS（[`Ctx::split_key`]。取り込みの中の BS も置いた所ごとに別）
    pub key: Arc<str>,
    /// BS を通った回（通るたびに増える、同じ BS の中で比べる番号）
    pub pass: usize,
    /// 外の面（光束の `turn` で指す名前。[`crate::turn_points`]）。分ける面・理想面は None
    pub face: Option<BsFace>,
}

impl BsFace {
    /// 面が付くガラス（キューブ・六角柱は貼り合わせた 2 つのプリズム: 口 A・C の側と B・D の側。平板は 1 つ）
    pub(crate) fn glass(self) -> u8 {
        match self {
            BsFace::A | BsFace::C | BsFace::Front | BsFace::Back => 0,
            BsFace::B | BsFace::D => 1,
        }
    }
}

/// 展開中の BS の情報
#[derive(Clone)]
pub(crate) struct SplitInfo {
    /// BS の座標（大域）
    s: (V3, M3),
    /// 分岐のない BS で、1 回目に出た口（後ろのブロックが続く口）
    pub(crate) fwd: usize,
    off: bool,
    /// BS を置いた並びとその中の位置
    pub(crate) parent: Arc<Vec<Block>>,
    pub(crate) pidx: usize,
    /// BS を置いたときの段の全部（外から。最後が BS を置いた並びの段）
    pub(crate) plevels: Vec<Level>,
    /// BS の外の群ごと（内から外へ）の、群の初めから BS までの面の数（座標ブレークを除く）
    pub(crate) skipped: Vec<usize>,
    pub(crate) spec: Arc<SplitterSpec>,
    pub(crate) id: String,
    /// 写した並び・腕のブロック（アドレス）ごとの木の位置（ほかの展開で集めた置き方で合流したときも、腕に置いた品の
    /// 置いた所（`item_at`）が元のブロックと同じになるように）
    nodes: Arc<std::collections::HashMap<usize, crate::expand::NodePath>>,
}

/// 今たどっている並びの段
#[derive(Clone, Debug)]
pub(crate) enum Level {
    /// 群の中
    Group(Arc<crate::groups::GroupAt>),
    /// BS の分岐（BS の鍵、口）
    Branch { key: String, port: usize },
}

/// 経路の状態
#[derive(Default)]
pub(crate) struct SplitState {
    pub path: Vec<bool>,
    pub pos: usize,
    pub strict: bool,
    pub info: std::collections::HashMap<String, SplitInfo>,
    /// 一番外の並びなら空
    pub levels: Vec<Level>,
    /// 群の中から外へ出てたどった面の範囲（群の所、[`Ctx::own_ranges`]）
    pub(crate) outside: Vec<(String, [usize; 2])>,
    /// カタログの品の中身の群に入る前: 品の外の基準のフォルダ（[`Ctx::group_level`] が取る）
    pub(crate) item_base: Option<std::path::PathBuf>,
    /// 写した並びと BS の指定。展開の終わりまで持つ（鍵・木の位置はアドレスで覚えるので、捨てると、後で読んだ品の中身が
    /// 同じアドレスに来て取り違える）
    pub(crate) kept: Vec<Arc<Vec<Block>>>,
    pub(crate) kept_specs: Vec<Arc<SplitterSpec>>,
    /// 復路が BS で A 以外の口へ出た（前のブロックはもう戻らない）
    pub stopped: bool,
    /// 分岐の先まで進んだ（経路の終わり）
    pub done: bool,
    pub passes: usize,
    /// strict で経路の文字が足りなくなった
    pub need: bool,
    /// 復路が分岐の無い BS で A 以外の口へ出た（光束の `turn` では戻った先を置けない）
    pub loose: bool,
    /// 同じ経路で一度通った BS へ合流で戻った回数（輪の周回）
    pub rings: usize,
    /// strict で輪の周回が [`RING_TRIPS`] を超えた（[`paths`] の一覧に入れない）
    pub over: bool,
    /// 合流（[`Block::Join`]）の先の BS の置き方（ほかの経路でたどったもの、鍵ごと）。最初に合流で要ったときに集める
    /// （合流は取り込んだ品の中にもありうるので、木を見て前もって集めるかを決めない）
    pub(crate) places: Option<Arc<std::collections::HashMap<String, SplitInfo>>>,
    /// BS の置き方を集める（合流で経路を終える。[`join_places::splitter_places`]）
    pub(crate) collect:
        Option<Rc<std::cell::RefCell<std::collections::HashMap<String, SplitInfo>>>>,
}

/// BS の面で折り返して、分岐の無い口へ出た誤り
fn no_branch(id: &str, out: usize) -> lensbench_core::Error {
    let port = ["A", "B", "C", "D"][out];
    format!(
        "turn: the beam turned in BS {id} leaves by port {port}, which has no branch (write the arms as the BS ports b, c and d)"
    )
    .into()
}

/// 経路の文字列（T・R、大小どちらも）
pub(crate) fn parse_path(s: &str) -> lensbench_core::Result<Vec<bool>> {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            'T' | 't' => Ok(true),
            'R' | 'r' => Ok(false),
            _ => Err(format!("path {s}: letters must be T or R").into()),
        })
        .collect()
}

mod hex;
mod join_places;

/// BS の鍵の、品の前置き（品のファイル・項目・置いた所 at）
fn item_key(l: &crate::Loading, item: &str, at: &str) -> String {
    format!("{}#{item}@{at}/", l.file.display())
}
pub use join_places::splitter_frames;
#[doc(hidden)]
pub use join_places::splitter_place_keys;
pub(crate) use join_places::splitter_places_cached;

impl<'a, 'b> Ctx<'a, 'b> {
    fn split_key(&self, id: &str) -> String {
        let mut k = String::new();
        let items = self.loading[self.outer..]
            .iter()
            .filter_map(|l| Some((l, l.item.as_ref()?)));
        for ((l, it), at) in items.zip(&self.item_at) {
            k.push_str(&item_key(l, it, at));
        }
        k.push_str(id);
        k
    }

    fn letter(&mut self, arm: Arm) -> lensbench_core::Result<bool> {
        let st = &mut self.split;
        st.passes += 1;
        if st.passes > MAX_PASSES {
            return Err(format!(
                "the BS is passed more than {MAX_PASSES} times (the path keeps coming back)"
            )
            .into());
        }
        if st.pos < st.path.len() {
            st.pos += 1;
            return Ok(st.path[st.pos - 1]);
        }
        if st.strict {
            // 経路の文字が足りない（[`crate::paths`] が次の文字を試す）
            st.need = true;
            return Err("the BS path has too few letters".into());
        }
        Ok(arm == Arm::T)
    }

    /// 今の位置の座標系（次の面へ渡す座標系、面 1 の前が原点）
    pub(crate) fn current_frame(&self) -> (V3, M3) {
        let (mut o, mut r) = ([0.0; 3], I3);
        for d in &self.sf {
            (_, (o, r)) = step_frame(o, r, d);
        }
        (o, r)
    }

    /// 座標系を (ot, rt) へ移す: 直前の面の厚さで z を、座標ブレーク（順序 0）で x・y と向きを
    pub(crate) fn goto(&mut self, ot: V3, rt: M3) {
        if self.sf.is_empty() {
            self.put(crate::cb([0.0; 5], 0, 0.0));
        }
        let (o, r) = self.current_frame();
        let dv = mtv(&r, sub(ot, o));
        let ang = xyz_angles(&mm(&transpose(&r), &rt));
        let snap = |v: f64, eps: f64| if v.abs() < eps { 0.0 } else { v };
        // 向きを変えて新しい軸の上を進むときは、回す座標ブレークの厚さで進む（OpticStudio の書き方と同じ。
        // 近軸の追跡が軸の上の長さを数えるように、ずらしで移さない）
        let dn = mtv(&rt, sub(ot, o));
        let turn = ang.iter().any(|a| a.abs() >= 1e-10);
        if turn && dn[0].abs() < 1e-12 && dn[1].abs() < 1e-12 && dn[2].abs() >= 1e-12 {
            let d = [
                0.0,
                0.0,
                snap(ang[0], 1e-10),
                snap(ang[1], 1e-10),
                snap(ang[2], 1e-10),
            ];
            self.put(crate::cb(d, 0, dn[2]));
            return;
        }
        let d = [
            snap(dv[0], 1e-12),
            snap(dv[1], 1e-12),
            snap(ang[0], 1e-10),
            snap(ang[1], 1e-10),
            snap(ang[2], 1e-10),
        ];
        self.sf.last_mut().expect("non-empty surfaces").t += snap(dv[2], 1e-12);
        if d.iter().any(|&v| v != 0.0) {
            self.put(crate::cb(d, 0, 0.0));
        }
    }

    /// 傾いた面から、光の進む軸に沿った座標系 (ot, rt) へ移す。回してからずらす座標ブレーク（順序 1）1 枚で、軸の上の長さは
    /// その厚さで進む（傾いた面の法線の向きに厚さで進むと、近軸の追跡がそれを光路の長さに数える）。横のずれの有無で面の数は
    /// 変わらない（状態で偏心が違っても面が対応する）。軸に平行な座標からは [`Self::goto`] と同じ
    pub(crate) fn leave(&mut self, ot: V3, rt: M3) {
        let (o, r) = self.current_frame();
        if dot(col(&r, 2), col(&rt, 2)).abs() >= 1.0 - 1e-12 {
            self.goto(ot, rt);
            return;
        }
        let dn = mtv(&rt, sub(ot, o)).map(|v| if v.abs() < 1e-12 { 0.0 } else { v });
        // 順序 1 は z → y → x の順に回す: 逆の回転の角の符号を替えたもの
        let ang =
            xyz_angles(&mm(&transpose(&rt), &r)).map(|a| if a.abs() < 1e-10 { 0.0 } else { -a });
        self.put(crate::cb([dn[0], dn[1], ang[0], ang[1], ang[2]], 1, dn[2]));
    }

    /// BS を口 p から通す（面を足して、出る口の軸へ移す）。出る口を返す
    fn split_pass(&mut self, key: &str, p: usize, t: bool) -> lensbench_core::Result<usize> {
        let (v, out) = self.split.info[key].spec.seq(p, t);
        self.split_faces(key, v, out)
    }

    /// BS の面の列 v（面の番号と作用）を足し、口 out の軸へ移す
    fn split_faces(
        &mut self,
        key: &str,
        v: Vec<(usize, Act)>,
        out: usize,
    ) -> lensbench_core::Result<usize> {
        let info = self.split.info[key].clone();
        let sp = &info.spec;
        let faces = sp.faces();
        let coat = sp.split_coat()?;
        let si = sp.split_index();
        let (so, sr) = info.s;
        // 通った面（系の面の番号）と、最初の面の座標（形を別に描く六角柱の基準）
        let first = self.sf.len() + 1;
        let name: Arc<str> = key.into();
        let mut first_frame = None;
        for (k, act) in v {
            let f = &faces[k];
            self.goto(add(so, mv(&sr, f.o)), mm(&sr, &f.r));
            first_frame.get_or_insert_with(|| (self.current_frame(), self.sf.len() + 1));
            let c = if k == si {
                coat.clone()
            } else {
                f.coat.clone()
            };
            let mut s = Surface {
                ap: f.ap,
                semi: f.semi,
                // 大きさを書かない理想の BS の面は光線から（非順次の場面の板の大きさにもなる）
                semi_auto: f.semi <= 0.0,
                coat: c,
                comment: format!("{} {}", info.id, if k == si { "split" } else { "face" }),
                ..Default::default()
            };
            match act {
                Act::T(m) => s.mat = Material::parse(&m),
                Act::R(m) => {
                    s.mat = Material::Mirror;
                    s.reflect = Some(Reflect {
                        mat: m,
                        n: Vec::new(),
                    });
                    self.parity = -self.parity;
                }
            }
            self.put(s);
            if let Some(o) = self.map.last_mut() {
                o.bs = Some(BsAt {
                    key: name.clone(),
                    pass: first,
                    face: sp.face_name(k),
                });
            }
        }
        if sp.form == SplitForm::Hex {
            if let Some((fr, j0)) = first_frame {
                self.hex_drawn(key, fr, j0, (first..=self.sf.len()).collect());
            }
        }
        let (po, pr) = sp.port(out);
        let pr = if self.parity < 0.0 {
            mm(&pr, &Y180)
        } else {
            pr
        };
        self.goto(add(so, mv(&sr, po)), mm(&sr, &pr));
        Ok(out)
    }

    /// BS を口 p から通す。光束の `turn` の次の折り返しがこの BS の面なら、そこで折り返して通る（join は合流で入った）。
    /// 出る口と、折り返したか
    fn bs_pass(
        &mut self,
        key: &str,
        p: usize,
        join: bool,
    ) -> lensbench_core::Result<(usize, bool)> {
        let Some(f) = self.bs_turn(key)? else {
            let t = self.letter(self.split.info[key].spec.arm)?;
            return Ok((self.split_pass(key, p, t)?, false));
        };
        let id = self.split.info[key].id.clone();
        if join {
            return Err(
                format!("turn: BS {id} is entered by a join, so it can't be turned in").into(),
            );
        }
        let (v, out) = self.turn_seq(key, p, f)?;
        Ok((self.split_faces(key, v, out)?, true))
    }

    /// BS key を通るとき、光束の `turn` の次の折り返しがこの BS の面でこの回なら、その面の番号（[`SplitterSpec::faces`]）。
    /// BS の面の折り返しは並びの最後で、向きによらず前の折り返しから通った回数（`pass`）で数える。数えるのは
    /// 次の折り返しの block がこの BS のときだけで、OFF の BS を通るのも 1 回（その回なら誤り）
    pub(crate) fn bs_turn(&mut self, key: &str) -> lensbench_core::Result<Option<usize>> {
        let info = &self.split.info[key];
        let Some(t) = self.turn.next().cloned() else {
            return Ok(None);
        };
        if t.block != info.id {
            return Ok(None);
        }
        let id = &info.id;
        let Some(face) = t.face else {
            return Err(format!(
                "turn: block {id} is a BS, so write the face to turn in (face a to d of a cube, front or back of a plate)"
            )
            .into());
        };
        let k = self.turn.seen;
        self.turn.seen += 1;
        if k != t.pass {
            return Ok(None);
        }
        let sp = &info.spec;
        let err = |why: &str| -> lensbench_core::Result<Option<usize>> {
            Err(format!("turn: BS {id} face {}: {why}", face.name()).into())
        };
        if self.turn.count() + 1 < self.turn.at.len() {
            return err("a turn at a BS face must be the last turn");
        }
        if key != id {
            return err("a BS inside an import can't be turned in");
        }
        if info.off {
            return err("the BS is OFF");
        }
        if info.plevels.iter().any(|l| matches!(l, Level::Group(_))) {
            return err("a BS inside a group can't be turned in");
        }
        let n = match sp.form {
            SplitForm::Ideal => return err("an ideal BS has no faces to turn in"),
            SplitForm::Cube | SplitForm::Hex => 4,
            SplitForm::Plate => 2,
        };
        let Some(k) = (0..n).find(|&k| sp.face_name(k) == Some(face)) else {
            return err(match (sp.form, face) {
                (SplitForm::Plate, BsFace::Front | BsFace::Back) => {
                    "the face splits the beam (write R in the path for its reflection)"
                }
                (SplitForm::Plate, _) => "a plate has the faces front and back",
                (SplitForm::Hex, _) => "a hexagonal prism has the faces a, b, c and d",
                _ => "a cube has the faces a, b, c and d",
            });
        };
        self.turn.bs = true;
        Ok(Some(k))
    }

    /// BS の面 f（外の面の番号）で折り返して口 p から通る面の列と出る口。分ける面を通るたびに経路の文字を 1 つ使う
    /// （面 f に当たる前と、BS の中で反射した後）。外（空気の側）から当たる面での反射は文字を使わない
    fn turn_seq(
        &mut self,
        key: &str,
        p: usize,
        f: usize,
    ) -> lensbench_core::Result<(Vec<(usize, Act)>, usize)> {
        let info = self.split.info[key].clone();
        let sp = &info.spec;
        let g = || sp.glass.clone();
        let air = || "AIR".to_string();
        let split = |t: bool| if t { Act::T(g()) } else { Act::R(g()) };
        let pair = |p: usize, t: bool| if t { TPAIR[p] } else { RPAIR[p] };
        let miss = |out: usize| -> lensbench_core::Result<(Vec<(usize, Act)>, usize)> {
            let port = ["A", "B", "C", "D"];
            Err(format!(
                "turn: BS {} face {}: the beam doesn't meet the face on this pass (it goes from port {} to port {})",
                info.id,
                sp.face_name(f).map_or("", BsFace::name),
                port[p],
                port[out]
            )
            .into())
        };
        Ok(match sp.form {
            SplitForm::Cube | SplitForm::Hex if f == p => (vec![(p, Act::R(g()))], p),
            SplitForm::Cube | SplitForm::Hex => {
                let t1 = self.letter(sp.arm)?;
                let o1 = pair(p, t1);
                if f != o1 {
                    return miss(o1);
                }
                let t2 = self.letter(sp.arm)?;
                let o2 = pair(o1, t2);
                (
                    vec![
                        (p, Act::T(g())),
                        (4, split(t1)),
                        (o1, Act::R(air())),
                        (4, split(t2)),
                        (o2, Act::T(air())),
                    ],
                    o2,
                )
            }
            _ => {
                // 平板: 分けない面 o（f）。表の側の口は A・C、裏の側は B・D
                let s = sp.split_index();
                let front_side = p == 0 || p == 2;
                if front_side != (s == 0) {
                    // 分けない面の側から入る: 外で反射して分ける面の反射と同じ口の側へ
                    (vec![(f, Act::R(g()))], RPAIR[p])
                } else {
                    if !self.letter(sp.arm)? {
                        return miss(RPAIR[p]);
                    }
                    // 分ける面を透過して裏で反射し、分ける面で抜ける（T）か、もう 1 往復して裏から抜ける（R）
                    if self.letter(sp.arm)? {
                        (
                            vec![(s, Act::T(g())), (f, Act::R(air())), (s, Act::T(air()))],
                            RPAIR[p],
                        )
                    } else {
                        (
                            vec![
                                (s, Act::T(g())),
                                (f, Act::R(air())),
                                (s, Act::R(air())),
                                (f, Act::T(air())),
                            ],
                            TPAIR[p],
                        )
                    }
                }
            }
        })
    }

    /// 往路で BS の面で折り返して口 out へ出た（BS は並び siblings の idx）: A なら前のブロックを戻る。ほかの口なら
    /// その口の分岐へ進み、分岐の無い BS なら後ろのブロックがその口の先に続く（折り返さずに出た口と同じ）
    fn bs_turned_out(
        &mut self,
        key: &str,
        out: usize,
        siblings: &[Block],
        idx: usize,
    ) -> lensbench_core::Result<()> {
        let info = self.split.info.get_mut(key).expect("BS passed");
        if out == A {
            return self.finish_turn(siblings, idx);
        }
        if info.spec.has_branches() {
            return self.traverse_branch(key, out);
        }
        info.fwd = out;
        Ok(())
    }

    /// 分岐（口 port の先）を進む。終わりまで進んだら経路の終わり
    pub(crate) fn traverse_branch(&mut self, key: &str, port: usize) -> lensbench_core::Result<()> {
        let spec = self.split.info[key].spec.clone();
        let bl = spec.branch(port);
        self.split.levels.push(Level::Branch {
            key: key.to_string(),
            port,
        });
        let mut r = Ok(());
        for (i, x) in bl.iter().enumerate() {
            if self.split.done {
                break;
            }
            r = self.block(x, bl, i);
            if r.is_err() {
                break;
            }
        }
        self.split.levels.pop();
        r?;
        self.split.done = true;
        Ok(())
    }

    /// 往路で BS に来た（口 A から）
    pub(crate) fn splitter_forward(
        &mut self,
        id: &str,
        spec: &SplitterSpec,
        place: &Place,
        siblings: &[Block],
        idx: usize,
    ) -> lensbench_core::Result<()> {
        spec.check(id)?;
        if spec.has_branches() && idx + 1 < siblings.len() {
            return Err(format!(
                "BS {id}: no block can go after a BS with branches (t, r, d); write it in the branch"
            ).into());
        }
        let key = self.split_key(id);
        let measuring = self.kept.measuring > 0;
        let on = place.on && !measuring;
        if self.sf.is_empty() {
            self.put(crate::cb([0.0; 5], 0, 0.0));
        }
        let s = if let Some(at) = &spec.at {
            if place.moved() {
                return Err(format!("BS {id}: at can't be used with decenter or tilt").into());
            }
            if self.moved_in > 0 {
                return Err(format!(
                    "BS {id}: a BS placed in global coordinates (at) can't be inside a decentered or tilted block, or one kept as air"
                )
                .into());
            }
            at.frame()
        } else {
            let (o, r) = self.current_frame();
            let r = if self.parity < 0.0 { mm(&r, &Y180) } else { r };
            let [dx, dy] = place.decenter;
            let [tx, ty, tz] = place.tilt;
            apply_cb(
                o,
                r,
                &Tilt {
                    d: [dx, dy, tx, ty, tz],
                    order: 0,
                },
            )
        };
        // 写した並び・腕のブロックも、元のブロックと同じ木の位置を出どころにする（腕の中の面がそのブロックの面になる）
        let parent = self.copy_list(siblings);
        let spec_copy = Arc::new(spec.clone());
        self.split.kept_specs.push(spec_copy.clone());
        for (a, b) in [
            (&spec.ports.b, &spec_copy.ports.b),
            (&spec.ports.c, &spec_copy.ports.c),
            (&spec.ports.d, &spec_copy.ports.d),
        ] {
            self.alias_nodes(a, b);
        }
        let mut nodes = std::collections::HashMap::new();
        for l in [
            &parent[..],
            &spec_copy.ports.b,
            &spec_copy.ports.c,
            &spec_copy.ports.d,
        ] {
            self.copy_nodes(l, &mut nodes);
        }
        self.copy_group_nodes(&mut nodes);
        self.split.info.insert(
            key.clone(),
            SplitInfo {
                s,
                fwd: B,
                off: !on,
                parent,
                pidx: idx,
                plevels: self.split.levels.clone(),
                skipped: self.skipped_faces(),
                spec: spec_copy,
                id: id.to_string(),
                nodes: Arc::new(nodes),
            },
        );
        if !on {
            self.bs_turn(&key)?;
            self.collect_place(&key);
            if measuring && place.on {
                // 中の面を入れて測る（中の厚みを変えると、残す空気の長さも変わる）。経路の文字は使わない
                let start = self.sf.len();
                self.split_pass(&key, A, true)?;
                self.tag_split(id, start);
            } else if place.off == OffMode::Air {
                self.kept.splitters.push(id.to_string());
                self.gap(spec.length());
            }
            if spec.has_branches() {
                let done = self.split.done;
                self.traverse_branch(&key, B)?;
                // 測っているだけなら、光は空気で残すブロックの後ろへ続く
                self.split.done = done || !measuring;
            }
            return Ok(());
        }
        if spec.at.is_some() {
            self.head_into(id, &key, A)?;
        }
        let start = self.sf.len();
        let (out, turned) = self.bs_pass(&key, A, false)?;
        self.tag_split(id, start);
        if turned {
            self.collect_place(&key);
            return self.bs_turned_out(&key, out, siblings, idx);
        }
        if !spec.has_branches() {
            self.split
                .info
                .get_mut(&key)
                .expect("entry inserted above")
                .fwd = out;
        }
        self.collect_place(&key);
        if spec.has_branches() {
            self.traverse_branch(&key, out)?;
        }
        Ok(())
    }

    /// BS の置き方を集める（[`join_places::splitter_places`] の間だけ。最初にたどった置き方）
    fn collect_place(&mut self, key: &str) {
        if let Some(c) = &self.split.collect {
            c.borrow_mut()
                .entry(key.to_string())
                .or_insert_with(|| self.split.info[key].clone());
        }
    }

    /// 合流: BS id へ口 port から入る（[`Block::Join`]）。BS をまだ通っていなければ、ほかの経路でたどった置き方を使う
    pub(crate) fn join_forward(&mut self, id: &str, port: usize) -> lensbench_core::Result<()> {
        // 空気で残すブロックの中の合流は、経路を変えない
        if self.kept.measuring > 0 {
            return Ok(());
        }
        let key = self.split_key(id);
        if self.split.collect.is_some() {
            // 置き方を集める間は、合流で経路を終える
            self.split.done = true;
            return Ok(());
        }
        if self.split.info.contains_key(&key) {
            // 同じ経路で通った BS へ戻る（輪を 1 周した）
            self.split.rings += 1;
            if self.split.strict && self.split.rings > RING_TRIPS {
                self.split.over = true;
                return Err(
                    format!("join to {id}: more than {RING_TRIPS} trips around the ring").into(),
                );
            }
        } else {
            if self.split.places.is_none() {
                let within = &self.loading[..self.outer];
                self.split.places = Some(splitter_places_cached(
                    self.project,
                    self.env,
                    self.cache,
                    within,
                )?);
            }
            let places = self.split.places.as_ref().expect("collected above");
            let Some(info) = places.get(&key).cloned() else {
                return Err(format!(
                    "join to {id}: no BS {id} is placed on a path that doesn't go through a join"
                )
                .into());
            };
            self.nodes
                .extend(info.nodes.iter().map(|(k, v)| (*k, v.clone())));
            self.split.info.insert(key.clone(), info);
        }
        let info = self.split.info[&key].clone();
        if info.off {
            return Err(format!("join to {id}: BS {id} is OFF").into());
        }
        self.head_into(id, &key, port)?;
        let start = self.sf.len();
        let (out, _) = self.bs_pass(&key, port, true)?;
        self.tag_split(id, start);
        self.join_onward(&key, &info, out, start)?;
        self.split.done = true;
        Ok(())
    }

    /// 大域に置いた BS・合流の口へ入る光束は、口の外から口へ向かう（口の座標の z は外向き。鏡の後の向きは parity で逆）。
    /// 口の面に沿って来る（直角の配置で口を選び間違えた）光束は、内積が丸めで負になっても入らないので誤り
    fn head_into(&self, id: &str, key: &str, port: usize) -> lensbench_core::Result<()> {
        let info = &self.split.info[key];
        let (_, r) = self.current_frame();
        let (_, pr) = info.spec.port(port);
        let out_dir = mv(&mm(&info.s.1, &pr), [0.0, 0.0, 1.0]);
        let dir = scale(mv(&r, [0.0, 0.0, 1.0]), self.parity);
        if dot(dir, out_dir) > -HEAD_INTO_MIN {
            let name = ["A", "B", "C", "D"][port];
            return Err(format!("BS {id}: the beam doesn't head into port {name}").into());
        }
        Ok(())
    }

    /// 復路で分岐のない BS を通る（往路で出た口から入る）
    pub(crate) fn splitter_back(&mut self, id: &str) -> lensbench_core::Result<()> {
        let key = self.split_key(id);
        let Some(info) = self.split.info.get(&key).cloned() else {
            return Err(format!("BS {id}: not passed on the way out").into());
        };
        if info.off {
            self.bs_turn(&key)?;
            if info.spec.length() != 0.0 && self.split_off_air(&info) {
                self.gap(info.spec.length());
            }
            return Ok(());
        }
        let start = self.sf.len();
        let (out, turned) = self.bs_pass(&key, info.fwd, false)?;
        self.tag_split(id, start);
        if turned && out != A {
            return Err(no_branch(id, out));
        }
        if out != A {
            self.split.stopped = true;
            self.split.loose = true;
        }
        Ok(())
    }

    /// BS を通って sf の start から足した面に BS の id を付ける（口の先の面は入れない。往路も復路も。GUI の要素の
    /// 面の範囲・レンズデータの表で BS の面の行を選ぶ）。玉・群のパラメータ（System::units）は増やさないので
    /// note は使わない
    fn tag_split(&mut self, id: &str, start: usize) {
        if id.is_empty() {
            return;
        }
        for o in &mut self.map[start..] {
            if !o.blocks.iter().any(|b| b == id) {
                o.blocks.push(id.to_string());
            }
        }
    }

    fn split_off_air(&self, info: &SplitInfo) -> bool {
        match &info.parent[info.pidx] {
            Block::Splitter { place, .. } => place.off == OffMode::Air,
            _ => false,
        }
    }

    /// 復路で並びの初めまで戻った（levels はその並びまでの段の全部、外から）。BS の分岐なら BS を通り、群なら群の前の
    /// ブロックを戻る
    pub(crate) fn return_at(&mut self, levels: &[Level]) -> lensbench_core::Result<()> {
        let (key, port) = match levels.split_last() {
            None => return Ok(()),
            Some((Level::Group(g), outer)) => return self.return_from_group(g, outer),
            Some((Level::Branch { key, port }, _)) => (key.clone(), *port),
        };
        let info = self.split.info[&key].clone();
        if info.off {
            self.bs_turn(&key)?;
            if self.split_off_air(&info) {
                self.gap(info.spec.length());
            }
        } else {
            let start = self.sf.len();
            // BS を通る面は BS のブロックの面（腕の中の群から戻ったときも）
            let bs = info.parent.clone();
            let (out, _) = self.in_node(&bs[info.pidx], |c| c.bs_pass(&key, port, false))?;
            self.tag_split(&info.id, start);
            if out != A {
                if !info.spec.branch(out).is_empty() {
                    self.traverse_branch(&key, out)?;
                }
                self.split.stopped = true;
                return Ok(());
            }
        }
        self.back_seq(&info.parent, info.pidx, Some(&info.plevels))?;
        if self.split.stopped {
            return Ok(());
        }
        self.return_at(&info.plevels)
    }
}

/// 展開のしかた（合流の先の BS の置き方）
#[derive(Clone)]
pub(crate) enum Mode {
    /// ふつう（合流があれば、BS の置き方を集めて使う）
    Normal,
    /// BS の置き方を集める（合流で経路を終える）
    Collect(Rc<std::cell::RefCell<std::collections::HashMap<String, SplitInfo>>>),
}

impl Mode {
    /// 展開の始めの BS の状態
    pub(crate) fn split_state(
        &self,
        path: Option<&str>,
        strict: bool,
    ) -> lensbench_core::Result<SplitState> {
        Ok(SplitState {
            path: parse_path(path.unwrap_or(""))?,
            strict,
            collect: match self {
                Mode::Collect(c) => Some(c.clone()),
                Mode::Normal => None,
            },
            ..Default::default()
        })
    }
}

/// 展開（[`crate::expand::expand_body`]）を mode で
pub(crate) fn expand_mode(
    p: &crate::Project,
    env: &crate::Env,
    path: Option<&str>,
    search: bool,
    cache: Option<&crate::SourceCache>,
    within: &[crate::Loading],
    mode: Mode,
) -> Result<crate::expand::Walk, crate::ExpandError> {
    let p = &*crate::turn_edits::settle(p, env, cache)
        .map_err(|error| crate::ExpandError { error, block: None })?;
    // カタログの BS・プリズムの中身を品から（ブロックの位置は変わらないので、誤りのブロックの道はそのまま）
    let (resolved, coats) = crate::part_source::resolve_parts(p, env)
        .map_err(|error| crate::ExpandError { error, block: None })?;
    let p = resolved.as_ref().unwrap_or(p);
    let mut failed = None;
    crate::expand::expand_body(
        p,
        env,
        path,
        search,
        cache,
        within,
        &mut failed,
        mode,
        coats,
    )
    .map_err(|error| crate::ExpandError {
        error,
        block: failed.map(|n| crate::BlockAt::new(&p.blocks, n)),
    })
}

/// プロジェクトでとれるビームスプリッターの経路の全部（BS を通る順の T・R の文字列）。BS がなければ空。
/// 合流で同じ BS へ戻る輪は [`RING_TRIPS`] 周までの経路。
/// 経路は BS ごとに透過・反射を選んで、BS を通らなくなるまで（像面まで）たどったもの。経路ごとにブロックを
/// たどって面を並べる（BS の復路でどの口へ出るかは面の位置で決まるので、面は作る）が、系を組んで確かめる・
/// 自動の半直径を光線で求める・機構部品を置く段はしない（その段の誤りは、その経路を展開したときに出る）
pub fn paths(p: &crate::Project, env: &crate::Env) -> lensbench_core::Result<Vec<String>> {
    paths_cached(p, env, &crate::SourceCache::default())
}

/// [`paths`] で、ファイル・カタログから読んだものを cache で使い回す
pub fn paths_cached(
    p: &crate::Project,
    env: &crate::Env,
    cache: &crate::SourceCache,
) -> lensbench_core::Result<Vec<String>> {
    let mut out = Vec::new();
    let mut todo = vec![String::new()];
    while let Some(q) = todo.pop() {
        match crate::expand::expand_inner(p, env, Some(&q), true, Some(cache), &[])
            .map_err(crate::ExpandError::into_error)
        {
            Ok(crate::expand::Walk::Done(_) | crate::expand::Walk::Walked) => out.push(q),
            // 輪を回りすぎる経路は一覧に入れない
            Ok(crate::expand::Walk::Over) => {}
            Ok(crate::expand::Walk::Need) => {
                if out.len() + todo.len() > 1024 {
                    return Err("more than 1024 paths".into());
                }
                todo.push(format!("{q}R"));
                todo.push(format!("{q}T"));
            }
            Err(e) => {
                return Err(if q.is_empty() {
                    e
                } else {
                    format!("path {q}: {e}").into()
                })
            }
        }
    }
    if out == [""] {
        out.clear();
    }
    out.sort_by(|a, b| a.len().cmp(&b.len()).then(b.cmp(a)));
    Ok(out)
}
