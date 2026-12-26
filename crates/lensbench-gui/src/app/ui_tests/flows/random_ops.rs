//! 乱数の操作列（割り込みの総点検）: 画面にある部品を無作為に押し、打ちかけ・計算待ちのまま次の操作を重ねて、いつも
//! 成り立つはずのことを見る。ふだんは回さない（`#[ignore]`。`--ignored` で回す。環境変数は `docs/build.md`）
//!
//! - 落ちない・計算が片付く
//! - 画面の表の値 = 今の文書を別の場で読み直した値
//! - 文書は JSON に書いて読み直しても同じで、数でない値（NaN など）が入らない
//! - 1 つ戻してやり直すと同じ文書。全部戻すと初めの文書、全部やり直すと終わりの文書

use super::*;
use egui::accesskit::Role;
use egui::{Key, Modifiers};
use lensbench_project::Project;
use serde_json::Value;

/// 1 つの操作。字にして残し、同じ列を流し直せる
#[derive(Clone, Debug, PartialEq)]
enum Op {
    /// 役割・文言・同じ物の何番目か
    Click(String, String, usize),
    Menu(String, String, usize),
    Text(String),
    /// 貼り付け（タブと改行は \\t・\\n と書く）
    Paste(String),
    Key(String),
    /// 部品から (dx, dy) だけ引きずる
    Drag(String, String, usize, i32, i32),
    Wheel(String, String, usize, i32),
    Steps(usize),
    Settle,
}

impl Op {
    fn write(&self) -> String {
        match self {
            Op::Click(r, l, n) => format!("click\t{r}\t{l}\t{n}"),
            Op::Menu(r, l, n) => format!("menu\t{r}\t{l}\t{n}"),
            Op::Text(t) => format!("text\t{t}"),
            Op::Paste(t) => format!("paste\t{t}"),
            Op::Key(k) => format!("key\t{k}"),
            Op::Drag(r, l, n, x, y) => format!("drag\t{r}\t{l}\t{n}\t{x}\t{y}"),
            Op::Wheel(r, l, n, y) => format!("wheel\t{r}\t{l}\t{n}\t{y}"),
            Op::Steps(n) => format!("steps\t{n}"),
            Op::Settle => "settle".into(),
        }
    }

    fn read(s: &str) -> Option<Op> {
        let p: Vec<&str> = s.split('\t').collect();
        let t = |i: usize| p.get(i).map(|x| x.to_string());
        let n = |i: usize| p.get(i).and_then(|x| x.parse::<i32>().ok());
        Some(match *p.first()? {
            "click" => Op::Click(t(1)?, t(2)?, n(3)? as usize),
            "menu" => Op::Menu(t(1)?, t(2)?, n(3)? as usize),
            "text" => Op::Text(t(1)?),
            "paste" => Op::Paste(t(1)?),
            "key" => Op::Key(t(1)?),
            "drag" => Op::Drag(t(1)?, t(2)?, n(3)? as usize, n(4)?, n(5)?),
            "wheel" => Op::Wheel(t(1)?, t(2)?, n(3)? as usize, n(4)?),
            "steps" => Op::Steps(n(1)? as usize),
            "settle" => Op::Settle,
            _ => return None,
        })
    }
}

const KEYS: [(&str, Modifiers, Key); 38] = {
    const N: Modifiers = Modifiers::NONE;
    const C: Modifiers = Modifiers::COMMAND;
    const S: Modifiers = Modifiers::SHIFT;
    const A: Modifiers = Modifiers::ALT;
    [
        ("Enter", N, Key::Enter),
        ("Esc", N, Key::Escape),
        ("Tab", N, Key::Tab),
        ("S-Tab", S, Key::Tab),
        ("Up", N, Key::ArrowUp),
        ("Down", N, Key::ArrowDown),
        ("Left", N, Key::ArrowLeft),
        ("Right", N, Key::ArrowRight),
        ("S-Down", S, Key::ArrowDown),
        ("S-Right", S, Key::ArrowRight),
        ("C-Z", C, Key::Z),
        ("C-Y", C, Key::Y),
        ("C-A", C, Key::A),
        ("C-C", C, Key::C),
        ("C-X", C, Key::X),
        ("C-D", C, Key::D),
        ("C-K", C, Key::K),
        ("C-Enter", C, Key::Enter),
        ("C-Tab", C, Key::Tab),
        ("C-1", C, Key::Num1),
        ("C-2", C, Key::Num2),
        ("C-3", C, Key::Num3),
        ("C-4", C, Key::Num4),
        ("Delete", N, Key::Delete),
        ("Backspace", N, Key::Backspace),
        ("Insert", N, Key::Insert),
        ("A-Insert", A, Key::Insert),
        ("F2", N, Key::F2),
        ("F4", N, Key::F4),
        ("F5", N, Key::F5),
        ("F6", N, Key::F6),
        ("F9", N, Key::F9),
        ("F1", N, Key::F1),
        ("F11", N, Key::F11),
        ("Space", N, Key::Space),
        ("Home", N, Key::Home),
        ("End", N, Key::End),
        ("F10", N, Key::F10),
    ]
};

const TEXTS: [&str; 26] = [
    "1", "-5", "0", "12.5", "7", "abc", "12.", "-", "inf", "nan", "1e999", "2*3", "1/0", "1,5",
    "１２", "N-BK7", "MIRROR", "", "0.0001", "-1e-3", "Infinity", "L1", "1 2", "3mm", "100", "あ",
];

const PASTES: [&str; 8] = [
    "3.5",
    "1\\n2\\n3",
    "4\\t5\\n6\\t7",
    "abc\\tdef",
    "N-BK7\\nN-SF11",
    "",
    "1.5\\tN-BK7\\tx\\t9",
    "20\\n\\n30",
];

/// 押さない物: 窓・文書を替える、外のファイルを読む・書く、速さが目的のもの
const SKIP: [&str; 17] = [
    "Open",
    "Exit",
    "Quit",
    "New",
    "Close",
    "Restore",
    "Examples",
    "Sample",
    "Language",
    "日本語",
    "Save",
    "Recent",
    "separate window",
    "Export",
    "MTF map",
    "Huygens",
    "Image simulation",
];

/// 結果を書くフォルダ（`LB_RANDOM_OUT`、省くと一時フォルダ）
fn out_dir() -> PathBuf {
    std::env::var_os("LB_RANDOM_OUT").map_or_else(std::env::temp_dir, PathBuf::from)
}

/// 見本を、試験のガラスと見本のレンズのカタログで開く引数
fn open_with_lenses(rel: &str) -> Args {
    let mut a = super::open(rel);
    a.lens_dirs = vec![root()
        .join("examples/lenses")
        .to_string_lossy()
        .into_owned()];
    a
}

struct Rand(u64);

impl Rand {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }
}

/// 数の字を # に替えた形（表の升などを 1 つの種類と数える）
fn shape(l: &str) -> String {
    let mut out = String::new();
    for c in l.chars().take(60) {
        if c.is_ascii_digit() {
            if !out.ends_with('#') {
                out.push('#');
            }
        } else {
            out.push(c);
        }
    }
    out
}

struct Item {
    role: String,
    label: String,
    nth: usize,
    rect: egui::Rect,
}

impl Drive {
    fn items(&self) -> Vec<Item> {
        let screen = self.h.ctx.content_rect();
        let mut seen = std::collections::HashMap::<(String, String), usize>::new();
        let mut out = Vec::new();
        let all = self.h.query_all(by().predicate(|n| {
            !matches!(
                n.role(),
                Role::Window | Role::GenericContainer | Role::ScrollBar | Role::Unknown
            )
        }));
        for n in all {
            let a = n.accesskit_node();
            let label = a.label().or_else(|| a.value()).unwrap_or_default();
            let label = label.replace(['\t', '\n'], " ");
            let role = format!("{:?}", a.role());
            let k = seen.entry((role.clone(), label.clone())).or_default();
            let nth = *k;
            *k += 1;
            let Some(rect) = rect_of(&n) else { continue };
            if screen.contains(rect.center()) && rect.area() > 4.0 {
                out.push(Item {
                    role,
                    label,
                    nth,
                    rect,
                });
            }
        }
        out
    }

    fn place(&self, r: &str, l: &str, n: usize) -> Option<egui::Pos2> {
        let v = self.items();
        let it = v.iter().find(|i| i.role == r && i.label == l && i.nth == n);
        Some(it?.rect.center())
    }

    fn button(&mut self, pos: egui::Pos2, button: egui::PointerButton, pressed: bool) {
        self.h.event(egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }

    fn run_op(&mut self, op: &Op) -> bool {
        match op {
            Op::Click(r, l, n) | Op::Menu(r, l, n) => {
                let Some(p) = self.place(r, l, *n) else {
                    return false;
                };
                let b = if matches!(op, Op::Click(..)) {
                    egui::PointerButton::Primary
                } else {
                    egui::PointerButton::Secondary
                };
                self.h.hover_at(p);
                self.h.step();
                self.button(p, b, true);
                self.button(p, b, false);
                self.h.step();
            }
            Op::Text(t) => {
                self.h.event(egui::Event::Text(t.clone()));
                self.h.step();
            }
            Op::Paste(t) => {
                self.h.event(egui::Event::Paste(
                    t.replace("\\t", "\t").replace("\\n", "\n"),
                ));
                self.h.step();
            }
            Op::Key(k) => {
                let Some(&(name, m, key)) = KEYS.iter().find(|x| x.0 == k) else {
                    return false;
                };
                match name {
                    "C-C" => self.h.event(egui::Event::Copy),
                    "C-X" => self.h.event(egui::Event::Cut),
                    _ => self.h.key_press_modifiers(m, key),
                }
                self.h.step();
            }
            Op::Drag(r, l, n, x, y) => {
                let Some(p) = self.place(r, l, *n) else {
                    return false;
                };
                let to = p + egui::vec2(*x as f32, *y as f32);
                self.h.hover_at(p);
                self.h.step();
                self.button(p, egui::PointerButton::Primary, true);
                self.h.step();
                for k in 1..=4 {
                    self.h.hover_at(p + (to - p) * (k as f32 / 4.0));
                    self.h.step();
                }
                self.button(to, egui::PointerButton::Primary, false);
                self.h.step();
            }
            Op::Wheel(r, l, n, y) => {
                let Some(p) = self.place(r, l, *n) else {
                    return false;
                };
                self.wheel(p, egui::vec2(0.0, *y as f32));
            }
            Op::Steps(n) => self.h.run_steps(*n),
            Op::Settle => self.settle(),
        }
        true
    }

    fn pick(&self, r: &mut Rand) -> Option<Op> {
        let mut kinds = std::collections::BTreeMap::<(String, String), Vec<Item>>::new();
        for i in self.items() {
            if SKIP.iter().any(|s| i.label.contains(s)) || ["×", "+"].contains(&i.label.as_str()) {
                continue;
            }
            // 字だけの部品（図の字など）は少なめに
            if i.role == "Label" && r.n(8) > 0 {
                continue;
            }
            kinds
                .entry((i.role.clone(), shape(&i.label)))
                .or_default()
                .push(i);
        }
        let k = r.n(kinds.len().max(1));
        let v = kinds.into_values().nth(k)?;
        let i = &v[r.n(v.len())];
        let (a, b, c) = (i.role.clone(), i.label.clone(), i.nth);
        Some(match r.n(24) {
            0 | 1 => Op::Menu(a, b, c),
            2 => Op::Drag(a, b, c, r.n(300) as i32 - 150, r.n(200) as i32 - 100),
            3 => Op::Wheel(a, b, c, r.n(600) as i32 - 300),
            _ => Op::Click(a, b, c),
        })
    }

    /// 今の文書を別の場で読み直した表の行（読めなければ理由）
    fn fresh_rows(&self) -> Result<Vec<lens_data::Row>, String> {
        let base = self.app().c.d.loc.combo_path.clone().ok_or("no path")?;
        let f = base.with_file_name(format!("random{}.json", std::process::id()));
        let text = serde_json::to_string(&self.doc()).map_err(|e| e.to_string())?;
        crate::work_fs::with(|| {
            use lensbench_engine::{Request, Session};
            lensbench_core::vfs::write(&f, text.as_bytes()).map_err(|e| e.to_string())?;
            let mut q = self.app().c.load_req(&base);
            q.file = f.clone();
            q.history = lensbench_engine::LoadHistory::Clear;
            q.step = None;
            let s = Session::new();
            let r = s
                .request(Request::Load(Box::new(q)), None)
                .and_then(|_| s.call("surface", &json!({}), None))
                .map_err(|e| e.message.clone());
            let _ = std::fs::remove_file(&f);
            let v = serde_json::from_value(r?).map_err(|e| e.to_string())?;
            Ok(lens_data::parse_view(v).0)
        })
    }

    /// いつも成り立つはずのことを見る（計算が片付いた所で）
    fn check(&mut self, deep: bool) -> Result<(), String> {
        let doc = self.doc();
        let v = serde_json::to_value(&doc).map_err(|e| format!("write: {e}"))?;
        let back: Project =
            serde_json::from_value(v.clone()).map_err(|e| format!("reread: {e}"))?;
        if back != doc {
            return Err("the written document reads back different".into());
        }
        let c = &self.app().c;
        let ok = c.s.auto_build
            && !c.d.status.error
            && c.d.sys.build_failed.is_none()
            && c.d.sys.summary.is_some()
            && !doc.blocks.is_empty();
        if !deep || !ok {
            return Ok(());
        }
        let shown = format!("{:?}", c.d.sys.ld_rows);
        match self.fresh_rows() {
            Err(e) => Err(format!(
                "rows: shown without an error, but it does not read: {e}"
            )),
            Ok(r) if format!("{r:?}") != shown => {
                let n = c.d.sys.ld_rows.len();
                let at = r
                    .iter()
                    .zip(&c.d.sys.ld_rows)
                    .position(|(a, b)| format!("{a:?}") != format!("{b:?}"));
                let one = at.map(|k| format!("fresh {:?}\n  shown {:?}", r[k], c.d.sys.ld_rows[k]));
                Err(format!(
                    "rows: {n} shown, {} fresh, first {at:?} {one:?}",
                    r.len()
                ))
            }
            Ok(_) => Ok(()),
        }
    }

    fn walk(&mut self, first: &Project) -> Result<(), String> {
        // 打ちかけ・開いた物を閉じてから（打ちかけがあればここで決まる）
        for _ in 0..4 {
            self.h.key_press(Key::Escape);
            self.h.step();
        }
        self.h.ctx.memory_mut(|m| m.stop_text_input());
        self.settle();
        // 戻してある段は、やり直してから
        while self.app().c.can_undo(false) {
            self.command(Key::Y);
        }
        let last = self.doc();
        for (back, want) in [(true, first), (false, &last)] {
            let mut left = 300;
            while self.app().c.can_undo(back) && left > 0 {
                left -= 1;
                self.command(if back { Key::Z } else { Key::Y });
            }
            if left == 0 {
                return Err(format!("walk: never ends, back {back}"));
            }
            if self.doc() != *want {
                return Err(format!(
                    "walk: back {back} ends elsewhere: {}",
                    differ(want, &self.doc())
                ));
            }
        }
        self.check(true)
    }
}

/// 2 つの文書の違う所（`場所: 前 → 今`、はじめの 6 か所）
fn differ(a: &Project, b: &Project) -> String {
    if a == b {
        return "same".into();
    }
    fn go(at: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
                for k in keys {
                    let of =
                        |m: &serde_json::Map<String, Value>| m.get(k).cloned().unwrap_or_default();
                    go(&format!("{at}/{k}"), &of(x), &of(y), out);
                }
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                for (k, (x, y)) in x.iter().zip(y).enumerate() {
                    go(&format!("{at}/{k}"), x, y, out);
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                let same = x.iter().zip(y).take_while(|(x, y)| x == y).count();
                let of = |v: &[Value]| {
                    serde_json::to_string(&v[same.min(v.len())..]).unwrap_or_default()
                };
                out.push(
                    format!("{at}/{same}..: {} → {}", of(x), of(y))
                        .chars()
                        .take(600)
                        .collect(),
                );
            }
            _ if a != b => out.push(format!("{at}: {a} → {b}").chars().take(300).collect()),
            _ => {}
        }
    }
    let v = |p: &Project| serde_json::to_value(p).unwrap_or_default();
    let mut out = vec![];
    go("", &v(a), &v(b), &mut out);
    out.truncate(6);
    if out.is_empty() {
        "only parts that are not written to the file".into()
    } else {
        out.join("; ")
    }
}

/// 種 seed の列を流す。replay があればその列
fn run(file: &str, seed: u64, n: usize, replay: Option<&[Op]>) -> (Vec<Op>, Result<(), String>) {
    let log = std::cell::RefCell::new(Vec::<Op>::new());
    let what = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut r = Rand(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut d = if seed.is_multiple_of(3) {
            Drive::new("random", open_with_lenses(file))
        } else {
            Drive::quiet("random", open_with_lenses(file))
        };
        let (first, id) = (d.doc(), d.app().c.d.id);
        let mut todo = replay.map(|v| v.iter());
        for _ in 0..n {
            let op = match &mut todo {
                Some(it) => match it.next() {
                    Some(o) => o.clone(),
                    None => break,
                },
                None => {
                    let typing = d.h.ctx.text_edit_focused();
                    match r.n(if typing { 16 } else { 12 }) {
                        0 | 1 => Op::Key(KEYS[r.n(KEYS.len())].0.into()),
                        2 => Op::Key(["C-Z", "C-Y"][r.n(2)].into()),
                        3 if r.n(4) == 0 => Op::Paste(PASTES[r.n(PASTES.len())].into()),
                        3 => Op::Settle,
                        4 => Op::Steps(1 + r.n(4)),
                        5 | 12.. => Op::Text(TEXTS[r.n(TEXTS.len())].into()),
                        _ => match d.pick(&mut r) {
                            Some(o) => o,
                            None => Op::Steps(1),
                        },
                    }
                }
            };
            log.borrow_mut().push(op.clone());
            if std::env::var_os("LB_RANDOM_TRACE").is_some() {
                // 1 つずつ: 初めの文書との違い・下の行・フォーカス
                d.run_op(&op);
                let x = lensbench_project::doc_ops::diff(&first, &d.doc());
                let s = &d.app().c.d.status;
                let f = d.h.ctx.text_edit_focused();
                eprintln!(
                    "TRACE {} | typing {f} | error {} {} | {x:?}",
                    op.write().replace('\t', " "),
                    s.error,
                    s.text
                );
                continue;
            }
            let settled = matches!(log.borrow().iter().rev().nth(1), None | Some(Op::Settle));
            let was = d.doc();
            d.run_op(&op);
            if op == Op::Settle {
                d.check(true)?;
            } else if settled && replay.is_some() | (r.n(4) == 0) && d.doc() != was {
                // この操作の 1 段を戻してやり直す
                d.settle();
                let now = d.doc();
                if d.h.ctx.text_edit_focused()
                    || now == was
                    || matches!(&op, Op::Key(_))
                    || ["Undo", "Redo"].iter().any(|x| op.write().contains(x))
                {
                    continue;
                }
                d.command(Key::Z);
                if d.doc() != was && !d.h.ctx.text_edit_focused() {
                    let x = lensbench_project::doc_ops::diff(&was, &d.doc());
                    return Err(
                        format!("undo: one step back is not the document before: {x:?}")
                            .chars()
                            .take(900)
                            .collect(),
                    );
                }
                d.command(Key::Y);
                if d.doc() != now && !d.h.ctx.text_edit_focused() {
                    return Err("redo: not the document after".into());
                }
            }
        }
        d.settle();
        d.check(true)?;
        // 雛形などから新しい文書を開いていたら、段は別の文書のもの
        if d.app().c.d.id != id {
            return Ok(());
        }
        d.walk(&first)
    }));
    let r = match what {
        Ok(r) => r,
        Err(e) => {
            let t = e.downcast_ref::<String>().cloned();
            let t = t.or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
            Err(format!(
                "panic: {}",
                t.unwrap_or_default().chars().take(700).collect::<String>()
            ))
        }
    };
    (log.into_inner(), r)
}

fn kind(e: &str) -> String {
    e.split(':')
        .take(2)
        .collect::<Vec<_>>()
        .join(":")
        .chars()
        .take(60)
        .collect()
}

/// `LB_RANDOM_FILES`（見本の名前をコンマで）・`LB_RANDOM_SEED`（初めの種）・`LB_RANDOM_RUNS`・`LB_RANDOM_OPS`。
/// 見つけたら列を短くして `LB_RANDOM_OUT` のフォルダに書く。`LB_RANDOM_REPLAY` はその列を流し直す
#[test]
#[ignore = "takes minutes; see docs/build.md"]
fn random_operations() {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    if let Ok(f) = std::env::var("LB_RANDOM_REPLAY") {
        let text = std::fs::read_to_string(&f).unwrap();
        let mut it = text.lines();
        let head: Vec<&str> = it.next().unwrap().split('\t').collect();
        let ops: Vec<Op> = it.filter_map(Op::read).collect();
        let (_, r) = run(head[0], head[1].parse().unwrap(), ops.len(), Some(&ops));
        eprintln!("REPLAY {r:?}");
        return;
    }
    let files = var(
        "LB_RANDOM_FILES",
        "examples/projects/P5_triplet_blocks.json",
    );
    let files: Vec<&str> = files.split(',').collect();
    let first: u64 = var("LB_RANDOM_SEED", "1").parse().unwrap();
    let runs: u64 = var("LB_RANDOM_RUNS", "10").parse().unwrap();
    let n: usize = var("LB_RANDOM_OPS", "60").parse().unwrap();
    let out = out_dir();
    let mut bad = 0;
    for seed in first..first + runs {
        let file = files[seed as usize % files.len()];
        let (log, r) = run(file, seed, n, None);
        let Err(e) = r else { continue };
        bad += 1;
        // 半分ずつ、次に 1 つずつ抜いて短くする
        let k = kind(&e);
        let name = Path::new(file).file_stem().unwrap().to_string_lossy();
        let raw: Vec<String> = log.iter().map(Op::write).collect();
        let _ = std::fs::write(
            out.join(format!("{name}-{seed}.raw")),
            format!("{file}\t{seed}\n{}\n# {e}\n", raw.join("\n")),
        );
        // 片付かない計算が残っていると、次の App も待ち続ける
        if e.contains("still busy") {
            eprintln!("RANDOM {file} {seed}: {e}");
            break;
        }
        let (mut keep, mut why) = (log, e.clone());
        let mut size = keep.len().div_ceil(2);
        let t0 = Instant::now();
        while size > 0 && t0.elapsed() < Duration::from_secs(240) {
            let mut at = 0;
            while at < keep.len() && t0.elapsed() < Duration::from_secs(240) {
                let mut v = keep.clone();
                v.drain(at..(at + size).min(v.len()));
                match run(file, seed, v.len(), Some(&v)).1 {
                    Err(e) if kind(&e) == k => {
                        keep = v;
                        why = e;
                    }
                    _ => at += size,
                }
            }
            size = if size == 1 { 0 } else { size.div_ceil(2) };
        }
        let text: Vec<String> = keep.iter().map(Op::write).collect();
        let head = format!("{file}\t{seed}");
        let _ = std::fs::write(
            out.join(format!("{name}-{seed}.txt")),
            format!(
                "{head}\n{}\n# {}\n# first: {}\n",
                text.join("\n"),
                why.replace('\n', "\n# "),
                e.replace('\n', "\n# ")
            ),
        );
        eprintln!("RANDOM {file} {seed}: {} operations: {why}", keep.len());
    }
    eprintln!("RANDOM done: {bad} of {runs}");
}

/// 欄と表の升の 1 種類ずつに、入らない値・境の値を打ち、文書・下の行の文・戻せるかを表にして出す
/// （`LB_RANDOM_FILES`・`LB_RANDOM_OUT`）
#[test]
#[ignore = "takes minutes; see docs/build.md"]
fn bad_values_in_every_field() {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let out = out_dir();
    let texts = ["abc", "", "0", "-7.5", "1e999", "nan", "1e30", "2*3", "1,5"];
    for file in var(
        "LB_RANDOM_FILES",
        "examples/projects/P5_triplet_blocks.json",
    )
    .split(',')
    {
        let mut rows = Vec::<String>::new();
        let mut d = Drive::quiet("bad values", open_with_lenses(file));
        let mut done = std::collections::BTreeSet::<String>::new();
        let tabs: Vec<Item> = d.items().into_iter().filter(|i| i.role == "Tab").collect();
        let ids: Vec<String> = d.ids();
        let mut places: Vec<(String, String)> = tabs
            .into_iter()
            .map(|t| ("Tab".to_string(), t.label))
            .collect();
        places.push(("tree".into(), "System".into()));
        places.extend(ids.into_iter().map(|i| ("tree".to_string(), i)));
        for (what, name) in places {
            if what == "Tab" {
                let Some(p) = d.place(&what, &name, 0) else {
                    continue;
                };
                d.click_at(p);
            } else {
                d.press_row(&name);
            }
            let start = d.doc();
            for it in d.items() {
                let field = matches!(
                    it.role.as_str(),
                    "TextInput" | "MultilineTextInput" | "SpinButton"
                );
                let cell = it.label.starts_with("Surface ") || it.label.starts_with("Row ");
                let key = format!("{what} {} {}", it.role, shape(&it.label));
                if !(field || cell) || !done.insert(key) {
                    continue;
                }
                for t in texts {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let (role, nth) = (it.role.clone(), it.nth);
                        let l = it.label.clone();
                        let f: Match =
                            std::rc::Rc::new(move |x: &str, r| x == l && format!("{r:?}") == role);
                        let p = d.target(&it.label, f, |v| (nth < v.len()).then_some(nth));
                        d.h.state_mut().c.info("");
                        let had: std::collections::HashSet<String> =
                            d.texts().into_iter().collect();
                        d.click_at(p.center());
                        if field {
                            d.type_enter(t);
                        } else {
                            if t.is_empty() {
                                d.h.key_press(Key::Delete);
                            } else {
                                d.h.event(egui::Event::Text(t.into()));
                                d.h.run_steps(2);
                                d.h.key_press(Key::Enter);
                            }
                            d.settle();
                        }
                        let held = d.h.ctx.text_edit_focused();
                        let c = &d.app().c;
                        let mut text = c.d.status.text.clone();
                        if text.is_empty() {
                            text = "-".into();
                        }
                        let mut out = format!(
                            "{}{}\t{text}",
                            if c.d.status.error { "E" } else { "." },
                            if held { "H" } else { "." }
                        );
                        if held {
                            let new: Vec<String> =
                                d.texts().into_iter().filter(|x| !had.contains(x)).collect();
                            out += &format!(
                                " || {}",
                                new.join(" | ").chars().take(160).collect::<String>()
                            );
                        }
                        let bad = d.check(true).err().unwrap_or_default();
                        for _ in 0..2 {
                            d.h.key_press(Key::Escape);
                            d.h.step();
                        }
                        d.settle();
                        let now = d.doc();
                        let mut undone = "same document".to_string();
                        if now != start {
                            let x = format!("{:?}", lensbench_project::doc_ops::diff(&start, &now));
                            undone = format!("changed {}", x.chars().take(200).collect::<String>());
                            let mut left = 5;
                            while d.doc() != start && d.app().c.can_undo(true) && left > 0 {
                                d.command(Key::Z);
                                left -= 1;
                            }
                            undone += &format!(
                                "\tundo x{}{}",
                                5 - left,
                                if d.doc() == start { "" } else { " NOT BACK" }
                            );
                        }
                        out += &format!("\t{undone}\t{}", bad.replace('\n', " "));
                        out
                    }));
                    let r = r.unwrap_or_else(|_| "PANIC".into());
                    let stop = r == "PANIC" || r.contains("NOT BACK");
                    rows.push(format!(
                        "{what} {name}\t{} {}\t{t:?}\t{r}",
                        it.role, it.label
                    ));
                    if stop {
                        break;
                    }
                }
            }
        }
        let name = Path::new(file)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        std::fs::write(out.join(format!("bad-{name}.tsv")), rows.join("\n")).unwrap();
        eprintln!("BAD {file}: {} tries", rows.len());
    }
}

/// 欄の種類ごとに、値を 1 字ずつ打ちかけて止め、キーか画面のボタンで割り込んだ後の文書を、Enter で決めた文書と比べて表にする
/// （`LB_RANDOM_FILES`・`LB_RANDOM_OUT`。`LB_RANDOM_PART` = `番号/全部の数` で分ける）
#[test]
#[ignore = "takes minutes; see docs/build.md"]
fn interrupted_typing() {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let out = out_dir();
    let file = var(
        "LB_RANDOM_FILES",
        "examples/projects/P5_triplet_blocks.json",
    );
    let part = var("LB_RANDOM_PART", "0/1");
    let (part, of) = part.split_once('/').unwrap();
    let (part, of): (usize, usize) = (part.parse().unwrap(), of.parse().unwrap());
    let text = var("LB_RANDOM_TEXT", "7.25");
    // 選ぶ物・役割・文言
    let fields = [
        ("@", "SpinButton", "Decenter x"),
        ("@", "SpinButton", "Gap after"),
        ("System", "TextInput", "Name"),
        ("System", "SpinButton", "Entrance pupil diameter [mm]"),
        ("System", "Button", "Row 2 y [°]"),
        ("System", "Button", "Surface 1 Thickness"),
        ("System", "Button", "Surface 1 Comment"),
    ];
    let start = |f: &(&str, &str, &str)| {
        let mut d = Drive::quiet("typing", open_with_lenses(&file));
        let id = if f.0 == "@" {
            d.ids()[0].clone()
        } else {
            f.0.to_string()
        };
        d.press_row(&id);
        let was = d.doc();
        let (role, l) = (f.1.to_string(), f.2.to_string());
        let m: Match = std::rc::Rc::new(move |x: &str, r| x == l && format!("{r:?}") == role);
        let p = d.target(f.2, m, |v| (!v.is_empty()).then_some(0));
        d.click_at(p.center());
        if f.1 != "Button" {
            d.h.key_press_modifiers(Modifiers::COMMAND, Key::A);
            d.h.step();
        }
        for c in text.chars() {
            d.h.event(egui::Event::Text(c.into()));
            d.h.step();
        }
        (d, was)
    };
    let mut rows = Vec::new();
    let only = var("LB_RANDOM_FIELD", "");
    for f in fields.iter().filter(|f| f.2.contains(&only)) {
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (mut d, was) = start(f);
            d.h.key_press(Key::Enter);
            d.settle();
            let done = d.doc();
            let mut v: Vec<Op> = KEYS.iter().map(|k| Op::Key(k.0.into())).collect();
            let mut seen = std::collections::BTreeSet::new();
            for i in d.items() {
                let skip = SKIP.iter().any(|s| i.label.contains(s)) || i.label == "×";
                let text = matches!(i.role.as_str(), "Label" | "TextRun");
                if !skip && !text && seen.insert((i.role.clone(), shape(&i.label))) {
                    v.push(Op::Click(i.role, i.label, i.nth));
                }
            }
            (was, done, v)
        }));
        let Ok((was, done, ops)) = got else {
            rows.push(format!("{}\tnot found", f.2));
            continue;
        };
        rows.push(format!("{}\tEnter writes it: {}", f.2, was != done));
        for (k, op) in ops.iter().enumerate() {
            if k % of != part {
                continue;
            }
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (mut d, was) = start(f);
                let id = d.app().c.d.id;
                if !d.run_op(op) {
                    return "not on the screen".to_string();
                }
                d.settle();
                let held = d.h.ctx.text_edit_focused();
                if d.app().c.d.id != id {
                    return "another document".into();
                }
                let now = d.doc();
                let what = if now == done {
                    "kept".to_string()
                } else if now == was {
                    "GONE".to_string()
                } else {
                    let x = format!("{:?}", lensbench_project::doc_ops::diff(&done, &now));
                    format!("OTHER {}", x.chars().take(260).collect::<String>())
                };
                let mut n = 0;
                if !held {
                    while d.doc() != was && d.app().c.can_undo(true) && n < 6 {
                        d.command(Key::Z);
                        n += 1;
                    }
                }
                let back = if held {
                    ""
                } else if d.doc() == was {
                    "back"
                } else {
                    "NOT BACK"
                };
                format!(
                    "{what}\theld={held}\tundo x{n} {back}\t{}",
                    d.check(true).err().unwrap_or_default()
                )
            }));
            let r = r.unwrap_or_else(|_| "PANIC".into());
            rows.push(format!("{}\t{}\t{r}", f.2, op.write().replace('\t', " ")));
            std::fs::write(out.join(format!("typing-{part}.tsv")), rows.join("\n")).unwrap();
        }
    }
    std::fs::write(out.join(format!("typing-{part}.tsv")), rows.join("\n")).unwrap();
}

/// 最適化の計算を待つ間に操作 1 つを割り込ませ、終わった後の「適用」が割り込みの編集を消さないこと（断るか、変数だけが
/// 変わる）と、全部戻すと初めの文書になることを見る
#[test]
#[ignore = "a long search; see docs/build.md"]
fn interrupted_runs() {
    let click = |r: &str, l: &str| Op::Click(r.into(), l.into(), 0);
    let key = |k: &str| Op::Key(k.into());
    let typed = |cell: &str, v: &str, end: &str| {
        let r = if cell.starts_with("Surface") {
            "Button"
        } else {
            "SpinButton"
        };
        vec![
            click("Tab", "Lens Data"),
            Op::Steps(2),
            click(r, cell),
            Op::Steps(2),
            Op::Text(v.into()),
            key(end),
        ]
    };
    let mut sets: Vec<Vec<Op>> = vec![
        vec![],
        typed("Surface 2 Thickness", "3.3", "Enter"),
        typed("Surface 2 Thickness", "3.3", "Esc"),
        typed("Entrance pupil diameter [mm]", "7.5", "Enter"),
        vec![key("C-Z")],
        vec![key("F9")],
        vec![key("Esc")],
        vec![key("F9"), key("F9")],
        vec![
            click("Tab", "Lens Data"),
            Op::Steps(2),
            click("Button", "+ Surface"),
        ],
        vec![
            click("Tab", "Lens Data"),
            Op::Steps(2),
            click("Button", "+ Surface"),
            key("C-Z"),
        ],
        vec![
            click("Tab", "Lens Data"),
            Op::Steps(2),
            click("Button", "+ Surface"),
            key("C-Z"),
            key("C-Y"),
        ],
    ];
    sets.push(
        [
            typed("Surface 2 Thickness", "3.3", "Enter"),
            vec![key("C-Z")],
        ]
        .concat(),
    );
    let mut bad = vec![];
    for ops in sets {
        let mut d = Drive::new(
            "interrupted run",
            open_with_lenses("examples/projects/P6_states_focus_group.json"),
        );
        let first = d.doc();
        d.optimize_panel();
        // 割り込む間が要るので、時間で止める探しを足して長くする
        for (k, v) in [
            ("hammer", "true"),
            ("hammer.rounds", "0"),
            ("hammer.seconds", "1.5"),
        ] {
            d.h.state_mut().c.d.p.opt.set.insert(k.into(), v.into());
        }
        d.settle();
        let name = format!("▶ {} (F9)", RunKind::Optimize.label());
        let p = d.find(&name, None).center();
        d.h.hover_at(p);
        d.h.step();
        d.button(p, egui::PointerButton::Primary, true);
        d.button(p, egui::PointerButton::Primary, false);
        d.h.step();
        d.h.run_steps(3);
        let hit: Vec<bool> = ops.iter().map(|o| d.run_op(o)).collect();
        d.settle();
        let edited = d.doc();
        let mut after = "no Apply".to_string();
        if d.place("Button", "Apply", 0).is_some() {
            d.press("Apply");
            let now = d.doc();
            let run = d.app().c.d.p.runs.shown(RunKind::Optimize);
            let note = run.and_then(|r| r.note.clone());
            after = format!("{} | note {note:?}", differ(&edited, &now));
            if note.is_some() && now != edited {
                bad.push(format!("{ops:?}: refused, but {after}"));
            }
        }
        let walk = d.walk(&first);
        println!(
            "RUN {ops:?} hit {hit:?} | edit {} | apply {after}",
            differ(&first, &edited)
        );
        if let Err(e) = walk {
            bad.push(format!("{ops:?}: {e}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
