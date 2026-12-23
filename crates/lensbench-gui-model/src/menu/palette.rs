//! パレット（Ctrl+K）で探す物: メニューの全部の項目（[`super::rows`] の表）に、ツリーの物（要素・状態・光束・光源・
//! 機構部品）、カタログの品番（Enter で足す）、パラメータの名前（`3.t`。`3.t = 5` と打てば値を変える）、画面が持つ
//! 行（開いているパネル・別の窓）を足す。並べ方と絞り込みは [`lensbench_gui_base::palette`]

use lensbench_docedit::runs::RunKind;
use lensbench_docedit::tree::What;
use lensbench_gui_base::colors::ACCENTS;
use lensbench_gui_base::frame::Area;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::palette::{matches, Item};

use super::rows::run_kinds;
use super::{area_title, Cmd, Host, Mark, Menu, Row};
use crate::panel::Panel;

/// カタログの品番・パラメータを探し始める字の数と、出す行の数
const PART_MIN: usize = 3;
const FOUND_MAX: usize = 20;

/// 打った字に合ったカタログの品とパラメータ（字・一覧・系が変わったときだけ探し直す）
#[derive(Default)]
pub struct Found {
    key: Option<(String, u64, usize)>,
    /// メーカーと品番
    parts: Vec<(String, String)>,
    params: Vec<String>,
}

impl Found {
    /// 打った字 `q` に合う物を探す。`rev` は文書の版、`parts` はカタログのメーカーと品番、`names` はパラメータの名前の
    /// 全部（要るときだけ呼ぶ）
    pub fn look_up<'a>(
        &mut self,
        q: &str,
        rev: u64,
        parts: impl ExactSizeIterator<Item = (&'a str, &'a str)>,
        names: impl FnOnce() -> Vec<String>,
    ) {
        let key = (q.to_string(), rev, parts.len());
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let parts = find_parts(parts, q);
        let (name, _) = param_query(q);
        let low = name.to_lowercase();
        let mut params = Vec::new();
        // 名前は「3.t」「G1.shift」の形なので、点を打ってから探す
        if name.contains('.') && !name.contains(char::is_whitespace) {
            params = names();
            params.retain(|n| n.to_lowercase().starts_with(&low));
            // 「=」の前は名前の全部
            if q.contains('=') {
                params.retain(|n| *n == name);
            }
            params.truncate(FOUND_MAX);
        }
        *self = Found {
            key: Some(key),
            parts,
            params,
        };
    }
}

/// パラメータの名前と、値を変えるなら新しい値（`3.t`・`3.t = 5`）
fn param_query(q: &str) -> (&str, Option<f64>) {
    match q.split_once('=') {
        Some((n, x)) => (
            n.trim(),
            x.trim().parse().ok().filter(|x: &f64| x.is_finite()),
        ),
        None => (q.trim(), None),
    }
}

/// 品番の合う品。頭から合うものを先に
fn find_parts<'a>(
    rows: impl Iterator<Item = (&'a str, &'a str)>,
    q: &str,
) -> Vec<(String, String)> {
    let q = q.trim().to_lowercase();
    if q.chars().count() < PART_MIN {
        return Vec::new();
    }
    let (mut head, mut rest) = (Vec::new(), Vec::new());
    for (vendor, part) in rows {
        let p = part.to_lowercase();
        let to = if p.starts_with(&q) {
            &mut head
        } else if p.contains(&q) || matches(&q, vendor, part) {
            &mut rest
        } else {
            continue;
        };
        if to.len() < FOUND_MAX {
            to.push((vendor.to_string(), part.to_string()));
        }
        if head.len() == FOUND_MAX {
            break;
        }
    }
    head.extend(rest);
    head.truncate(FOUND_MAX);
    head
}

/// パレットの行。`query` は打った字、`found` はその字で探した物、`own` は画面が持つ行（パネルと窓）。`to` は操作を画面の
/// 形に直す（画面に無い操作は None で、行を出さない）
pub fn items<C>(
    h: &dyn Host,
    query: &str,
    found: &Found,
    own: Vec<Item<C>>,
    to: impl Fn(Cmd) -> Option<C>,
) -> Vec<Item<C>> {
    let mut v = Vec::new();
    let mut add = |label: String, hint: String, cmd: Cmd| {
        let danger = cmd.danger();
        v.extend(to(cmd).map(|cmd| Item {
            label,
            hint,
            danger,
            cmd,
        }));
    };
    for m in Menu::ALL {
        let head = if m.named() { m.name() } else { "" };
        flatten(super::rows(h, m), head, &mut add);
    }
    add(
        tr("History").into(),
        "history undo redo steps".into(),
        Cmd::History,
    );
    // 設定はそれぞれの欄のまま回す
    for k in run_kinds() {
        // スクリプトは系を開いていなくても流せる
        if k != RunKind::Script && !h.has_system() {
            continue;
        }
        add(
            trf("Run with the current settings: {}", &[&tr(k.label())]),
            format!("run start {}", Panel::Run(k).names().1),
            Cmd::RunStart(k),
        );
    }
    for n in &h.tree().nodes {
        let (kind, words) = match &n.what {
            What::Element(_) => (tr("Element"), "element lens select"),
            What::State(_) => (tr("State"), "state configuration select"),
            What::Beam(_) => (tr("Beam"), "beam select"),
            What::Source(_) => (tr("Light source"), "light source select"),
            What::Mech(_) => (tr("Mechanical part"), "mechanical part select"),
            _ => continue,
        };
        let name = match n.note.is_empty() {
            true => n.name.clone(),
            false => format!("{} — {}", n.name, n.note),
        };
        let to = Cmd::Reveal(n.what.clone());
        add(format!("{kind}: {name}"), words.into(), to);
    }
    if h.tabs() > 1 {
        for (label, back) in [(tr("Next tab"), false), (tr("Previous tab"), true)] {
            let words = "next previous tab document";
            add(label.into(), words.into(), Cmd::CycleTab(back));
        }
    }
    v.extend(own);
    let mut add = |label: String, hint: &str, cmd: Cmd| {
        v.extend(to(cmd).map(|cmd| Item {
            label,
            hint: hint.into(),
            danger: false,
            cmd,
        }));
    };
    let frame = h.frame();
    for a in Area::ALL.into_iter().filter(|a| !frame.is_away(*a)) {
        let label = if h.zoomed() == Some(a) {
            trf("Restore area: {}", &[&area_title(a, h.space())])
        } else {
            trf("Enlarge area: {}", &[&area_title(a, h.space())])
        };
        add(label, "area enlarge maximize zoom restore", Cmd::Zoom(a));
    }
    for i in 0..ACCENTS.len() {
        let label = trf("Accent color {}", &[&(i + 1)]);
        add(label, "accent color", Cmd::Accent(i));
    }
    // 打った字で探した行は、行の絞り込みに必ず残るように、打った字を引く語にする
    let (_, value) = param_query(query);
    for p in &found.params {
        let (label, to) = match value {
            Some(x) => (trf("Set {} to {}", &[p, &x]), Cmd::SetParam(p.clone(), x)),
            None => (trf("Parameter: {}", &[p]), Cmd::ShowParam(p.clone())),
        };
        add(label, query, to);
    }
    for (vendor, part) in &found.parts {
        let label = trf("Add part: {}", &[&format!("{vendor} {part}")]);
        add(label, query, Cmd::AddPart(vendor.clone(), part.clone()));
    }
    v
}

/// メニューの行をパレットの行に。下のメニューの項目は「上の名前: 項目」（押せない項目は出さない）
fn flatten(rows: Vec<Row>, head: &str, add: &mut dyn FnMut(String, String, Cmd)) {
    for r in rows {
        match r {
            Row::Item(e) if e.on => {
                let label = match (head, e.mark) {
                    ("", Mark::Check(on)) => format!("{} ({})", e.label, on_off(on)),
                    ("", _) => e.label,
                    (h, Mark::Check(on)) => format!("{h}: {} ({})", e.label, on_off(on)),
                    (h, _) => format!("{h}: {}", e.label),
                };
                add(label, e.words, e.cmd);
            }
            Row::Sub(name, rows) => flatten(rows, &name, add),
            _ => {}
        }
    }
}

/// 入・切の今の様子
fn on_off(on: bool) -> &'static str {
    match on {
        true => tr("On"),
        false => tr("Off"),
    }
}
