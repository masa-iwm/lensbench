//! 光軸を折る機構部品の STEP の測り（`read_step_fold`）のうち、口・素子の穴の組み合わせが基本の形
//! （[`super::step_fold`]）と違う品: 調整ねじの穴がある直角のマウント、口が 2 つのプリズムの保持、素子の面の無いキューブ、
//! 楕円の素子・丸棒を斜めに切ったマウント、素子のセルが別の立体のマウント

use super::step_fold::{arc, cyl, plane};
use lensbench_catalog::step::read_step_fold;
use lensbench_project::MechSpec;

const S: f64 = std::f64::consts::FRAC_1_SQRT_2;
const X: [f64; 3] = [1.0, 0.0, 0.0];
const Y: [f64; 3] = [0.0, 1.0, 0.0];
const Z: [f64; 3] = [0.0, 0.0, 1.0];

/// 面 1 つ
enum Face {
    /// 円柱の内壁: 軸の上の点、軸、軸に沿う範囲、直径
    Bore([f64; 3], [f64; 3], (f64, f64), f64),
    /// 円柱の内壁の一部: [`Bore`] と同じ値と、弧の始めの角・幅 [°]（角の始まりは [`arc`]）
    Part([f64; 3], [f64; 3], (f64, f64), f64, (f64, f64)),
    /// 円柱の外形
    Rod([f64; 3], [f64; 3], (f64, f64), f64),
    /// 平面: 点と外向きの法線
    Flat([f64; 3], [f64; 3]),
}
use Face::{Bore, Flat, Part, Rod};

/// 立体（面の並び）の STEP
fn step(solids: &[Vec<Face>]) -> String {
    let mut d = String::from("ISO-10303-21;\nDATA;\n");
    let mut id = 100;
    for (i, faces) in solids.iter().enumerate() {
        let fs: Vec<String> = faces
            .iter()
            .map(|f| match *f {
                Bore(o, a, t, dia) => cyl(&mut d, &mut id, o, a, t, dia / 2.0, true),
                Part(o, a, t, dia, (from, w)) => arc(
                    &mut d,
                    &mut id,
                    (o, a),
                    t,
                    dia / 2.0,
                    true,
                    (from.to_radians(), w.to_radians()),
                ),
                Rod(o, a, t, dia) => cyl(&mut d, &mut id, o, a, t, dia / 2.0, false),
                Flat(o, n) => plane(&mut d, &mut id, o, n),
            })
            .collect();
        let k = 9000 + 2 * i;
        d += &format!(
            "#{k}=CLOSED_SHELL('',({}));\n#{}=MANIFOLD_SOLID_BREP('part{i}',#{k});\n",
            fs.join(","),
            k + 1
        );
    }
    d + "ENDSEC;\n"
}

fn frame(solids: &[Vec<Face>], hold: f64) -> MechSpec {
    read_step_fold(&step(solids), hold).unwrap().frame.unwrap()
}

fn bores(b: &[lensbench_project::BoreSpec]) -> Vec<(f64, f64, f64)> {
    b.iter().map(|b| (b.z0, b.z1, b.diameter)).collect()
}

/// 直角のキネマティックマウント: 調整ねじを回す工具の穴の軸が素子の穴の軸の上（光の口の軸から少しずれた所）で交わっていても、
/// 太い光の口の軸で測る
#[test]
fn light_ports_are_preferred_to_tool_holes() {
    let o = [0.0, 0.4, -0.4];
    let f = frame(
        &[vec![
            // 工具の穴（素子の裏。円柱の順は光の口より先）
            Bore(o, Z, (5.0, 12.0), 16.0),
            Bore(o, Y, (-12.0, -5.0), 16.0),
            Bore([0.0; 3], Z, (-24.0, -5.0), 22.0),
            Bore([0.0; 3], Y, (5.0, 24.0), 22.0),
            Bore([0.0; 3], [0.0, S, -S], (-8.0, 0.0), 25.5),
            Rod([0.0; 3], Z, (-24.0, 24.0), 48.0),
        ]],
        25.4,
    );
    let fold = f.fold.clone().expect("fold");
    assert_eq!(fold.z, 24.0, "{fold:?}");
    assert_eq!(bores(&f.bores), [(0.0, 13.0, 22.0)]);
    assert_eq!(bores(&fold.exit.bores), [(11.0, 24.0, 22.0)]);
}

/// 素子の表を受ける縁（素子の穴の口の側に続く、少し細い半周以上の内壁）を `fold.lip` に読む。縁の裏が z 0。離れた輪と、素子の穴より
/// ずっと細い穴は縁にしない。切り欠きのある縁は、入射面の向きの両端に壁があるときだけ読む（光が当たるのはその両端だけで、そこが
/// 切り欠きの縁を全周の穴に書くと切りすぎる）
#[test]
fn lip_in_front_of_the_element_is_measured() {
    let n = [0.0, S, -S];
    let ring = |lip: Vec<Face>| {
        let mut cell = vec![Bore([0.0; 3], n, (-8.0, 0.3), 25.6)];
        cell.extend(lip);
        let f = frame(
            &[
                vec![
                    Bore([0.0; 3], Z, (-24.0, -11.0), 22.0),
                    Bore([0.0; 3], Y, (11.0, 24.0), 22.0),
                    Rod([0.0; 3], Z, (-24.0, 24.0), 48.0),
                ],
                // 素子のセルは別の立体。調整機構の位置で、縁の裏は折れる点から 0.3 mm ずれている
                cell,
            ],
            25.4,
        );
        bores(&f.fold.expect("fold").lip)
    };
    let lip = |t: (f64, f64), dia: f64| ring(vec![Bore([0.0; 3], n, t, dia)]);
    assert_eq!(lip((0.3, 1.4), 24.1), [(-1.1, 0.0, 24.1)]);
    assert_eq!(lip((2.0, 3.1), 24.1), []);
    assert_eq!(lip((0.3, 1.4), 20.0), []);
    // 132° の 2 つの張り出し。角 0°・180° が入射面の向きの両端
    let two = |from: f64| {
        ring(
            [from, from + 180.0]
                .map(|a| Part([0.0; 3], n, (0.3, 1.4), 24.1, (a, 132.0)))
                .into(),
        )
    };
    assert_eq!(two(24.0), []);
    assert_eq!(two(114.0), [(-1.1, 0.0, 24.1)]);
}

/// 口が 2 つだけで素子の面が 45° の部品（直角プリズムの保持）は、素通りの無い折る部品
#[test]
fn two_ports_with_an_oblique_face_fold_the_axis() {
    let f = frame(
        &[vec![
            Bore([0.0; 3], Z, (-24.0, -14.0), 22.0),
            Bore([0.0; 3], Y, (14.0, 24.0), 22.0),
            // プリズムの斜面が当たる面（裏の向きに拾っても同じ）
            Flat([0.0; 3], [0.0, -S, S]),
            Rod([0.0; 3], Z, (-24.0, 24.0), 48.0),
        ]],
        25.4,
    );
    let fold = f.fold.clone().expect("fold");
    assert!(!fold.through && fold.z == 24.0, "{fold:?}");
    assert_eq!(bores(&f.bores), [(0.0, 13.0, 22.0)]);
    assert_eq!(bores(&fold.exit.bores), [(11.0, 24.0, 22.0)]);
}

/// 4 つの口がそろっていれば、素子の面が STEP に無くても光を分けるキューブ。口が 3 つだけなら形が決まらない
#[test]
fn four_ports_without_an_element_face_are_a_cube() {
    let ports = |n: usize| {
        let mut v = vec![
            Bore([0.0; 3], Z, (-20.0, -10.0), 13.0),
            Bore([0.0; 3], Z, (10.0, 20.0), 13.0),
            Bore([0.0; 3], Y, (-20.0, -10.0), 13.0),
            Bore([0.0; 3], Y, (10.0, 20.0), 13.0),
        ];
        v.truncate(n);
        v.push(Rod([0.0; 3], Z, (-20.0, 20.0), 40.0));
        [v]
    };
    let f = frame(&ports(4), 12.7);
    let fold = f.fold.clone().expect("fold");
    assert!(fold.through && fold.z == 20.0, "{fold:?}");
    assert_eq!(bores(&f.bores), [(0.0, 13.5, 13.0), (26.5, 40.0, 13.0)]);
    assert_eq!(bores(&fold.exit.bores), [(6.5, 20.0, 13.0)]);
    assert!(read_step_fold(&step(&ports(3)), 12.7).is_err());
}

/// 横の口の軸が素通りの軸から数 µm ずれた組立（ベースとインサートが別に描かれたキューブ）も、それぞれの口の軸で測る
#[test]
fn ports_slightly_off_each_other_are_measured_on_their_own_axes() {
    let f = frame(
        &[vec![
            Bore([0.0; 3], Z, (-15.0, -11.0), 12.0),
            Bore([0.0; 3], Z, (11.0, 15.0), 12.0),
            Bore([0.004, 0.0, 0.0], Y, (11.0, 15.0), 12.0),
            Flat([0.0; 3], [0.0, S, S]),
            Rod([0.0; 3], Z, (-15.0, 15.0), 30.0),
        ]],
        12.7,
    );
    let fold = f.fold.clone().expect("fold");
    assert!(fold.through, "{fold:?}");
    assert_eq!(bores(&f.bores), [(0.0, 9.0, 12.0), (21.0, 30.0, 12.0)]);
    assert_eq!(bores(&fold.exit.bores), [(6.0, 15.0, 12.0)]);
}

/// 口の側に素子径の浅い穴があっても、口が素子くらい太ければ、素子を外から差し込む窓（軸外放物面・楕円の素子のマウント）で、
/// 表が外に出たマウントではない
#[test]
fn wide_ports_are_not_the_legs_behind_an_exposed_element() {
    let f = frame(
        &[vec![
            Bore([0.0; 3], Z, (-24.0, -12.0), 25.0),
            Bore([0.0; 3], Y, (12.0, 24.0), 25.0),
            // 口は折れる点から (0, 1, −1) の側。窓はその側へ 4〜7 mm
            Bore([0.0; 3], [0.0, S, -S], (4.0, 7.0), 25.5),
            Flat([0.0; 3], [0.0, -S, S]),
            Rod([0.0; 3], Z, (-24.0, 24.0), 48.0),
        ]],
        25.4,
    );
    assert!(f.incidence.is_none(), "{f:?}");
    assert_eq!(f.fold.clone().expect("fold").z, 24.0);
}

/// 楕円の素子のマウント: 素子の穴は脚の軸に平行な円柱で、斜めの外の面に楕円の口を持つ。座は外の面の奥の平行な面、z 0 は外の面。
/// 素子の穴を広げる切り欠き（軸がずれた円柱）は、脚の穴を狭めない
#[test]
fn elliptical_pocket_is_an_exposed_mount() {
    // 外の面は y + z = 8、座は y + z = 2。素子の穴（軸 y）は外の面まで（頂点は (0, 20.75, −12.75)）
    let f = frame(
        &[vec![
            Bore([0.0; 3], Y, (-14.0, 20.75), 25.5),
            Bore([5.0, 0.0, 0.0], Y, (-13.0, 15.0), 17.0),
            Bore([0.0; 3], Y, (-24.0, -14.0), 10.0),
            Bore([0.0; 3], Z, (-17.0, -10.0), 16.0),
            Flat([0.0, 4.0, 4.0], [0.0, S, S]),
            Flat([0.0, 1.0, 1.0], [0.0, S, S]),
            Rod([0.0; 3], Y, (-24.0, 20.0), 34.0),
        ]],
        25.4,
    );
    assert_eq!(f.incidence, Some(45.0), "{f:?}");
    let h = f.holds.unwrap();
    assert!(
        h.diameter == 25.5 && h.seat_back && (h.seat_z - 6.0 * S).abs() < 1e-5,
        "{h:?}"
    );
    let r = f.rear.clone().expect("rear");
    // 口の中心は (0, 8, 0)。z の脚の軸は外の面の (0, 0, 8) を通り、中心から 8√2 ずれる。y の脚の軸は中心を通る
    assert!((r.forward.y + 8.0 / S).abs() < 1e-5, "{r:?}");
    assert_eq!(r.forward.bores.len(), 1, "{r:?}");
    let b = r.forward.bores[0];
    assert!(b.diameter == 16.0 && (b.z1 - 25.0).abs() < 1e-5, "{r:?}");
    assert!(r.back.y.abs() < 1e-5, "{r:?}");
    let last = r.back.bores.last().unwrap();
    assert!(
        last.diameter == 10.0 && (last.z1 - 32.0).abs() < 1e-5,
        "{r:?}"
    );
    assert!(r.back.bores.iter().all(|b| b.diameter != 7.0), "{r:?}");
}

/// 丸棒を斜めに切った面の座ぐりに素子を入れるマウント（脚の穴が無い）。奥行きは丸い底のいちばん奥まで
#[test]
fn obliquely_cut_rod_is_an_exposed_mount() {
    let f = frame(
        &[vec![
            Bore([0.0; 3], [0.0, S, S], (-6.5, 0.0), 27.0),
            Flat([0.0; 3], [0.0, S, S]),
            Flat([0.0, -6.5 * S, -6.5 * S], [0.0, S, S]),
            Rod([0.0; 3], Z, (-30.0, -20.0), 40.0),
        ]],
        25.4,
    );
    assert_eq!(f.incidence, Some(45.0), "{f:?}");
    let h = f.holds.unwrap();
    assert_eq!((h.diameter, h.seat_z, h.seat_back), (27.0, 6.5, true));
    assert!(f.rear.is_none(), "{f:?}");
    assert_eq!(f.outer_diameter, 40.0);
    assert!((f.length - 50.0 * S).abs() < 1e-5, "{f:?}");
}

/// 素子のセルが本体と別の立体の、表が外に出たマウント: 脚の穴・奥行き・幅は全部の立体から測る
#[test]
fn nested_cell_uses_the_bores_of_the_whole_mount() {
    let f = frame(
        &[
            vec![Bore([0.0; 3], [0.0, S, -S], (-5.0, 2.0), 25.5)],
            vec![
                Bore([0.0; 3], Z, (-15.0, -5.0), 16.0),
                Bore([0.0; 3], Y, (5.0, 20.0), 16.0),
                Rod([0.0; 3], X, (-20.0, 20.0), 10.0),
            ],
        ],
        25.4,
    );
    assert_eq!(f.incidence, Some(45.0), "{f:?}");
    assert_eq!(f.holds.unwrap().seat_z, 7.0);
    let r = f.rear.clone().expect("rear");
    assert_eq!(
        (r.forward.bores[0].diameter, r.back.bores[0].diameter),
        (16.0, 16.0)
    );
    assert!(f.outer_diameter >= 32.0, "{f:?}");
}

/// 蛍光フィルタのキューブ: 蛍光を取り出す 2 つの口が光軸から 3° 傾いている。入る口と横の口は、立体と円柱の軸の向きに
/// よらず、傾いていない口の組にする（素子の面があっても無くても）
#[test]
fn ports_on_the_axis_are_preferred_to_tilted_ports() {
    let (s, c) = 3f64.to_radians().sin_cos();
    let minus = |a: [f64; 3]| a.map(|x| -x);
    // 傾いた口は +z と、横の口の軸の `side` の側。円柱の軸の向きは `sgn`
    let solids = |side: f64, sgn: f64, face: bool| {
        let y = if sgn > 0.0 { Y } else { minus(Y) };
        let mut v = vec![
            Bore([0.0; 3], Z, (-9.0, 9.0), 12.0),
            Bore([0.0; 3], Y, (-9.0, 9.0), 12.0),
            Bore([0.0; 3], Z, (-20.0, -9.0), 13.0),
            if side * sgn > 0.0 {
                Bore([0.0; 3], y, (-20.0, -9.0), 13.0)
            } else {
                Bore([0.0; 3], y, (9.0, 20.0), 13.0)
            },
            Bore([0.0; 3], [s, 0.0, c], (9.0, 20.0), 13.0),
            Bore([0.0; 3], [s, side * c, 0.0], (9.0, 20.0), 13.0),
            Rod([0.0; 3], Z, (-20.0, 20.0), 40.0),
        ];
        if face {
            v.push(Flat([0.0; 3], [0.0, side * S, S]));
        }
        [v]
    };
    for face in [false, true] {
        for (side, sgn) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            let f = frame(&solids(side, sgn, face), 12.7);
            let fold = f.fold.clone().expect("fold");
            let at = format!("{side} {sgn} {face} {f:?}");
            assert!(fold.through, "{at}");
            assert_eq!(bores(&f.bores)[0], (0.0, 11.0, 13.0), "{at}");
            assert_eq!(
                bores(&fold.exit.bores).last(),
                Some(&(9.0, 20.0, 13.0)),
                "{at}"
            );
        }
    }
}

/// 台とインサートが別の立体のキューブ: インサートの口が台の口の軸から 0.13 mm ずれていても、細いインサートの口を読む
#[test]
fn ports_of_an_insert_slightly_off_the_base_are_read() {
    let mut base = vec![Rod([0.0; 3], Z, (-35.0, 35.0), 70.0)];
    let mut insert = vec![];
    let o = [0.13, 0.0, 0.0];
    for a in [Z, Y] {
        for (sgn, far, near) in [(-1.0, -35.0, -30.0), (1.0, 30.0, 35.0)] {
            base.push(Bore([0.0; 3], a, (far, near), 30.0));
            let t = if sgn < 0.0 { (-30.0, 0.0) } else { (0.0, 30.0) };
            insert.push(Bore(o, a, t, 29.2));
        }
    }
    let f = frame(&[base, insert], 30.0);
    let fold = f.fold.clone().expect("fold");
    assert_eq!(
        bores(&f.bores),
        [
            (0.0, 5.0, 30.0),
            (5.0, 20.4, 29.2),
            (49.6, 65.0, 29.2),
            (65.0, 70.0, 30.0)
        ],
        "{fold:?}"
    );
    assert_eq!(
        bores(&fold.exit.bores),
        [(14.6, 30.0, 29.2), (30.0, 35.0, 30.0)]
    );
}

/// 楕円の素子のキネマティックマウント: 動く板の素子の穴が入る口に平行で、軸が少しずれて口の向こうへ続く。折れる点は
/// 口の軸どうしの交点で、詳しい形もその点に合わせて置く
#[test]
fn an_offset_pocket_behind_the_port_does_not_move_the_fold() {
    let text = step(&[
        vec![
            Bore([0.0; 3], Z, (-38.0, -5.0), 42.0),
            Bore([0.0; 3], Y, (5.0, 38.0), 42.0),
            Rod([0.0; 3], Z, (-38.0, 38.0), 76.0),
        ],
        vec![
            Bore([0.0, 1.3, 0.0], Z, (-26.0, 36.0), 51.0),
            Flat([0.0; 3], [0.0, S, -S]),
        ],
    ]);
    let f = read_step_fold(&text, 50.8).unwrap().frame.unwrap();
    let fold = f.fold.clone().expect("fold");
    assert!(!fold.through, "{fold:?}");
    assert_eq!((fold.z, fold.exit.length), (38.0, 38.0));
    assert_eq!(bores(&f.bores), [(0.0, 17.0, 42.0)]);
    assert_eq!(bores(&fold.exit.bores), [(21.0, 38.0, 42.0)]);
}
