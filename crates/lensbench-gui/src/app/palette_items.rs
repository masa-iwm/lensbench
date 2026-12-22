//! パレット（Ctrl+K）で探す物: メニューの全部の項目（[`super::menu_items`] の表）に、ツリーの物（要素・状態・光束・光源・
//! 機構部品）、カタログの品番（Enter で足す）、パラメータの名前（`3.t`。`3.t = 5` と打てば値を変える）、開いているタブ・
//! パネル・別の窓を足す

use super::doc::DocAct;
use super::menu_items::{Mark, Menu, Row};
use super::menus::detach_label;
use super::*;
use lensbench_docedit::tree::What;

/// カタログの品番・パラメータを探し始める字の数と、出す行の数
const PART_MIN: usize = 3;
const FOUND_MAX: usize = 20;

/// 打った字に合ったカタログの品とパラメータ（字・一覧・系が変わったときだけ探し直す）
#[derive(Default)]
pub(super) struct Found {
    key: Option<(String, u64, usize)>,
    /// メーカーと品番
    parts: Vec<(String, String)>,
    params: Vec<String>,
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
        } else if p.contains(&q) || lensbench_gui_kit::palette::matches(&q, vendor, part) {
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

impl App {
    /// パレットの行
    pub(super) fn palette_items(&mut self) -> Vec<Item<Msg>> {
        let mut v = Vec::new();
        for m in Menu::ALL {
            let head = if m.named() { m.name() } else { "" };
            flatten(self.menu_rows(m), head, &mut v);
        }
        self.look_up();
        let mut push = |label: String, hint: String, cmd: Msg| {
            v.push(Item {
                label,
                hint,
                danger: false,
                cmd,
            })
        };
        push(
            tr("History").into(),
            "history undo redo steps".into(),
            Msg::ToggleHistory,
        );
        // 設定はそれぞれの欄のまま回す
        for k in crate::run_data::kinds() {
            // スクリプトは系を開いていなくても流せる
            if k != RunKind::Script && self.c.d.sys.summary.is_none() {
                continue;
            }
            push(
                trf("Run with the current settings: {}", &[&tr(k.label())]),
                format!(
                    "run start {}",
                    Kind::Run(k).tool().map_or("", |t| t.keywords)
                ),
                Msg::Run(RunAct::Open(k)),
            );
        }
        for n in &self.c.d.doc.tree().nodes {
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
            push(
                format!("{kind}: {name}"),
                words.into(),
                Msg::Reveal(n.what.clone()),
            );
        }
        if self.c.doc_count() > 1 {
            for (label, back) in [(tr("Next tab"), false), (tr("Previous tab"), true)] {
                let to = Msg::Doc(DocAct::Cycle(back));
                push(label.into(), "next previous tab document".into(), to);
            }
        }
        for p in self.c.d.lay.areas.tabs() {
            let name = match (&p.kind, p.kind.tool()) {
                (Kind::Analysis(a), _) => a.cmd.clone(),
                (_, Some(t)) => t.name.to_string(),
                _ => String::new(),
            };
            push(
                trf("Go to panel: {}", &[&p.title()]),
                format!("go focus panel {name}"),
                Msg::Focus(p.id),
            );
            let label = detach_label(cfg!(target_arch = "wasm32"));
            push(
                format!("{label}: {}", p.title()),
                format!("window monitor detach {name}"),
                Msg::ToWindow(p.id, None),
            );
        }
        for (k, t) in self.window_list() {
            push(
                trf("Go to window: {}", &[&t]),
                "go focus separate window".into(),
                Msg::RaiseWindow(k),
            );
        }
        for a in layout::Area::ALL {
            if self.c.s.frame.is_away(a) {
                continue;
            }
            let label = if self.areas_ui.zoomed == Some(a) {
                trf("Restore area: {}", &[&tr(a.name())])
            } else {
                trf("Enlarge area: {}", &[&tr(a.name())])
            };
            let words = "area enlarge maximize zoom restore";
            push(label, words.into(), Msg::ZoomArea(a));
        }
        for i in 0..colors::ACCENTS.len() {
            let label = trf("Accent color {}", &[&(i + 1)]);
            push(label, "accent color".into(), Msg::Accent(i));
        }
        // 打った字で探した行は、行の絞り込みに必ず残るように、打った字を引く語にする
        let q = self.palette.query.clone();
        let (_, value) = param_query(&q);
        for p in &self.found.params {
            let (label, to) = match value {
                Some(x) => (trf("Set {} to {}", &[p, &x]), Msg::SetParam(p.clone(), x)),
                None => (trf("Parameter: {}", &[p]), Msg::ShowParam(p.clone())),
            };
            push(label, q.clone(), to);
        }
        for (vendor, part) in &self.found.parts {
            let to = Msg::AddPart(vendor.clone(), part.clone());
            push(
                trf("Add part: {}", &[&format!("{vendor} {part}")]),
                q.clone(),
                to,
            );
        }
        v
    }

    /// 打った字に合うカタログの品とパラメータを探す
    fn look_up(&mut self) {
        let q = &self.palette.query;
        let rows = &self.c.browser.lenses;
        let key = (q.clone(), self.c.d.rev, rows.len());
        if self.found.key.as_ref() == Some(&key) {
            return;
        }
        let parts = find_parts(rows.iter().map(|r| (r.vendor.as_str(), r.part.as_str())), q);
        let (name, _) = param_query(q);
        let low = name.to_lowercase();
        let mut params = Vec::new();
        // 名前は「3.t」「G1.shift」の形なので、点を打ってから探す
        if name.contains('.') && !name.contains(char::is_whitespace) {
            let all = crate::param_pick::names(&self.c.param_sys(), crate::param_pick::Set::Any);
            let names = all.into_iter().map(|x| x.0);
            params = names
                .filter(|n| n.to_lowercase().starts_with(&low))
                .collect();
            // 「=」の前は名前の全部
            if q.contains('=') {
                params.retain(|n| *n == name);
            }
            params.truncate(FOUND_MAX);
        }
        self.found = Found {
            key: Some(key),
            parts,
            params,
        };
    }
}

/// メニューの行をパレットの行に。下のメニューの項目は「上の名前: 項目」（押せない項目は出さない）
fn flatten(rows: Vec<Row>, head: &str, out: &mut Vec<Item<Msg>>) {
    for r in rows {
        match r {
            Row::Item(e) if e.on => {
                let label = match (head, e.mark) {
                    ("", Mark::Check(on)) => format!("{} ({})", e.label, on_off(on)),
                    ("", _) => e.label,
                    (h, Mark::Check(on)) => format!("{h}: {} ({})", e.label, on_off(on)),
                    (h, _) => format!("{h}: {}", e.label),
                };
                out.push(Item {
                    label,
                    hint: e.words,
                    danger: matches!(
                        e.msg,
                        Msg::New
                            | Msg::Reload
                            | Msg::ClearRecent
                            | Msg::Doc(DocAct::Close(_) | DocAct::CloseAll)
                    ) || quits(&e.msg),
                    cmd: e.msg,
                });
            }
            Row::Sub(name, rows) => flatten(rows, &name, out),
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

fn quits(_m: &Msg) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return matches!(_m, Msg::Quit);
    #[cfg(target_arch = "wasm32")]
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn param_query_reads_a_name_and_a_value() {
        assert_eq!(param_query("3.t"), ("3.t", None));
        assert_eq!(param_query(" G1.shift = -2.5 "), ("G1.shift", Some(-2.5)));
        assert_eq!(param_query("3.t ="), ("3.t", None));
        assert_eq!(param_query("3.t = inf"), ("3.t", None));
    }

    /// 品番の頭から合う品が先。メーカーの名前と品番の一部でも引ける。短い字では探さない
    #[test]
    fn parts_are_found_by_number() {
        let rows = [("Acme", "X-AB100"), ("Acme", "AB100-A"), ("Other", "ZZ9")];
        let find = |q: &str| -> Vec<String> {
            (find_parts(rows.into_iter(), q).into_iter())
                .map(|x| x.1)
                .collect()
        };
        assert_eq!(find("ab100"), ["AB100-A", "X-AB100"]);
        assert_eq!(find("acme x-"), ["X-AB100"]);
        assert!(find("ab").is_empty());
    }
}
