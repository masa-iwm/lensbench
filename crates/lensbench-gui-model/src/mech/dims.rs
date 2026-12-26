//! 機構部品の寸法（[`MechSpec`]）の欄の決まり: 数の並び・保持・両端のねじ・穴

use lensbench_docedit::elem::{MechExt, MechPlacement};
use lensbench_gui_base::i18n::tr;
use lensbench_project::{BoreSpec, HoldSpec, MechOutline, MechSpec, SeatKind, ThreadEnd};

/// 部品 m の寸法（カタログの品なら品の寸法。読めない・機構部品でなければ None）
pub fn spec_of(m: &MechPlacement) -> Option<MechSpec> {
    match (&m.source, &m.mech) {
        (None, Some(x)) => Some(x.clone()),
        _ => m.lookup().ok()?.mech().cloned(),
    }
}

/// 数の欄 1 つ [mm]
pub struct Num {
    pub name: &'static str,
    pub hint: &'static str,
    /// 負の値も取る（z）
    pub signed: bool,
    pub value: fn(&mut MechSpec) -> Option<&mut f64>,
}

impl Num {
    /// 値の範囲
    pub fn range(&self) -> (f64, f64) {
        match self.signed {
            true => (f64::NEG_INFINITY, f64::INFINITY),
            false => (0.0, 1e5),
        }
    }
}

/// 外形の長さと径
pub fn size_nums(s: &MechSpec) -> [Num; 2] {
    let square = s.outline == MechOutline::Square;
    [
        Num {
            name: tr("Length"),
            hint: tr("Outline from z 0 to this length (0 uses the bores' z range)"),
            signed: false,
            value: |s| Some(&mut s.length),
        },
        Num {
            name: if square {
                tr("Side")
            } else {
                tr("Outer diameter")
            },
            hint: "",
            signed: false,
            value: |s| Some(&mut s.outer_diameter),
        },
    ]
}

/// ケージのロッドの間隔
pub fn rod_num() -> Num {
    Num {
        name: tr("Rod spacing"),
        hint: tr("Spacing of the cage rods (0 for no cage)"),
        signed: false,
        value: |s| Some(&mut s.rod_spacing),
    }
}

/// 保持径・座の z・最大の径
pub fn hold_nums() -> [Num; 3] {
    [
        Num {
            name: tr("Holding diameter"),
            hint: "",
            signed: false,
            value: |s| Some(&mut s.holds.as_mut()?.diameter),
        },
        Num {
            name: tr("Seat z"),
            hint: tr("z of the seat the front of the held element rests on"),
            signed: true,
            value: |s| Some(&mut s.holds.as_mut()?.seat_z),
        },
        Num {
            name: tr("Max diameter"),
            hint: tr("Largest element diameter for holders that clamp any diameter from the holding diameter up to this (0 for a fixed diameter)"),
            signed: false,
            value: |s| Some(&mut s.holds.as_mut()?.max_diameter),
        },
    ]
}

/// 端 back のねじの長さと引っ込み
pub fn end_nums(back: bool) -> [Num; 2] {
    let one = |name, hint, value| Num {
        name,
        hint,
        signed: false,
        value,
    };
    let hint = tr("From the end of the part to where the thread starts");
    if back {
        [
            one(tr("Thread length"), "", |s| {
                Some(&mut s.back_thread.as_mut()?.length)
            }),
            one(tr("Recess"), hint, |s| {
                Some(&mut s.back_thread.as_mut()?.recess)
            }),
        ]
    } else {
        [
            one(tr("Thread length"), "", |s| {
                Some(&mut s.front_thread.as_mut()?.length)
            }),
            one(tr("Recess"), hint, |s| {
                Some(&mut s.front_thread.as_mut()?.recess)
            }),
        ]
    }
}

/// 端 back のねじ
pub fn end(s: &mut MechSpec, back: bool) -> &mut Option<ThreadEnd> {
    if back {
        &mut s.back_thread
    } else {
        &mut s.front_thread
    }
}

/// ねじを付ける（名前は空のメス）・外す
pub fn set_end(t: &mut Option<ThreadEnd>, on: bool) {
    *t = on.then(|| ThreadEnd {
        thread: String::new(),
        male: false,
        length: 0.0,
        recess: 0.0,
    });
}

/// 光学素子を保持する（径は一番広い穴、無ければ 25.4 mm）・しない
pub fn set_holds(s: &mut MechSpec, on: bool) {
    let d = s.bores.iter().map(|b| b.diameter).fold(0.0, f64::max);
    s.holds = on.then_some(HoldSpec {
        diameter: if d > 0.0 { d } else { 25.4 },
        seat_z: 0.0,
        seat_back: false,
        max_diameter: 0.0,
        seat_kind: SeatKind::Fixed,
    });
}

/// was から座を自分で決めた寸法 s なら、座の決まり方（調整・未確認）の印を外す
pub fn settle_seat(was: &MechSpec, s: &mut MechSpec) {
    if let (Some(a), Some(b)) = (&was.holds, &mut s.holds) {
        if (a.seat_z, a.seat_back) != (b.seat_z, b.seat_back) {
            b.seat_kind = SeatKind::Fixed;
        }
    }
}

/// 最後の穴の後ろに、同じ径の穴を足す（部品の長さまで）
pub fn add_bore(s: &mut MechSpec) {
    let last = s.bores.last().copied();
    let z0 = last.map_or(0.0, |b| b.z1);
    s.bores.push(BoreSpec {
        z0,
        z1: if s.length > z0 { s.length } else { z0 + 1.0 },
        diameter: last.map_or(10.0, |b| b.diameter),
    });
}
