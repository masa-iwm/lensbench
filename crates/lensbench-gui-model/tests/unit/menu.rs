//! メニューの表・パレットの行と、画面に無い操作の行を除く決まり。画面は偽の [`Host`]

use std::rc::Rc;

use lensbench_docedit::board::{BoardSet, Compare};
use lensbench_docedit::doc_open::open;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::runs::RunKind;
use lensbench_docedit::selection::{Pick, Selection};
use lensbench_docedit::tree::{Tree, What};
use lensbench_gui_base::colors::Mode;
use lensbench_gui_base::frame::Frame;
use lensbench_gui_base::i18n::{tr, Lang};
use lensbench_gui_model::menu::palette::{items, Found};
use lensbench_gui_model::menu::{
    card_groups, doc_rows, prune, recent_label, rows, Cmd, Host, Menu, OpenDoc, Own, Row,
};
use lensbench_gui_model::node::{self, NodeItem};
use lensbench_gui_model::panel::Panel;
use lensbench_gui_model::plane::ViewPlane;
use lensbench_project::Project;
use serde_json::json;

/// 玉 L1・空気・玉 L2 の文書を開き、L1 を選んだ画面
struct Fake {
    p: Project,
    sel: Selection,
    recent: Vec<String>,
    docs: Vec<String>,
}

fn fake() -> Fake {
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50, "t": 4, "medium": "N-BK7"}, {"radius": -50}]}})
    };
    let blocks = json!([lens("L1"), {"type": "air", "id": "a1", "t": 5}, lens("L2")]);
    let v = json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 10},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": blocks,
    });
    let mut sel = Selection::default();
    sel.choose(Pick::Element("L1".into()));
    Fake {
        p: open(&v, std::path::Path::new(".")).unwrap(),
        sel,
        recent: Vec::new(),
        docs: vec!["a.zmx".into()],
    }
}

impl Fake {
    fn rows(&self) -> DocView {
        DocView::build(&self.p, None, &GuiView::default())
    }
}

impl Host for Fake {
    fn has_system(&self) -> bool {
        true
    }
    fn is_empty(&self) -> bool {
        false
    }
    fn is_new(&self) -> bool {
        false
    }
    fn has_file(&self) -> bool {
        false
    }
    fn samples(&self) -> Vec<String> {
        ["combos/a.json", "projects/b.json", "refs/A0/system.zmx"]
            .map(|f| format!("/s/examples/{f}"))
            .into()
    }
    fn recent(&self) -> Option<Vec<String>> {
        Some(self.recent.clone())
    }
    fn can_undo(&self, back: bool) -> bool {
        back
    }
    fn picked_acts(&self) -> Vec<NodeItem> {
        let (t, rows) = (self.tree(), self.rows());
        let k = node::picked(&t, &self.sel);
        k.map_or_else(node::no_acts, |k| {
            node::acts(&self.p, &rows, None, &t.nodes[k])
        })
    }
    fn compare(&self) -> Compare {
        Compare::Keep("K".into())
    }
    fn keeps(&self) -> Vec<String> {
        vec!["K".into()]
    }
    fn fitting_set(&self) -> Option<BoardSet> {
        None
    }
    fn sets(&self) -> Vec<BoardSet> {
        Vec::new()
    }
    fn plane(&self) -> ViewPlane {
        ViewPlane::Xz
    }
    fn frame(&self) -> Frame {
        Frame::default()
    }
    fn mode(&self) -> Mode {
        Mode::Dark
    }
    fn lang(&self) -> Lang {
        Lang::En
    }
    fn tree(&self) -> Rc<Tree> {
        Rc::new(Tree::build(&self.p, &GuiView::default(), &self.rows()))
    }
    fn open_docs(&self) -> Vec<OpenDoc> {
        let one = |(k, t): (usize, &String)| OpenDoc {
            id: k as u64 + 7,
            text: t.clone(),
            now: k == 0,
        };
        self.docs.iter().enumerate().map(one).collect()
    }
}

/// 行を字に（下のメニューは「> 名前」の後に字下げ、押せない項目は「-」、印の付いた項目は「*」）
fn text(rows: &[Row]) -> Vec<String> {
    let mut out = Vec::new();
    for r in rows {
        match r {
            Row::Sep => out.push("---".into()),
            Row::Head(t) => out.push(format!("# {t}")),
            Row::Own(o) => out.push(format!("<{o:?}>")),
            Row::Sub(n, v) => {
                out.push(format!("> {n}"));
                out.extend(text(v).iter().map(|l| format!("  {l}")));
            }
            Row::Item(e) => {
                let mark = if e.mark.state() == Some(true) {
                    "*"
                } else {
                    ""
                };
                let off = if e.on { "" } else { "-" };
                out.push(format!("{off}{mark}{}", e.label));
            }
        }
    }
    out
}

/// 選んだ要素の操作は、できるものだけ押せる（最初の要素は前へ動かせない）
#[test]
fn the_edit_menu_acts_on_the_picked_element() {
    let mut h = fake();
    let edit = |h: &Fake| text(&rows(h, Menu::Edit));
    let v = edit(&h);
    for on in [
        "Undo (Ctrl+Z)",
        "-Redo (Ctrl+Y)",
        "-Earlier",
        "Later",
        "Remove",
    ] {
        assert!(v.iter().any(|l| l == on), "{on}: {v:?}");
    }
    h.sel.clear();
    let v = edit(&h);
    for off in ["-Later", "-Lock", "-Remove"] {
        assert!(v.iter().any(|l| l == off), "{off}: {v:?}");
    }
}

/// 「＋ カードを足す」の群と順は、メニュー「解析」と同じ。打って絞っても、メニューに無い解析は出ない
#[test]
fn card_groups_match_the_menu() {
    let h = fake();
    let menu: Vec<_> = (rows(&h, Menu::Analyses).into_iter())
        .map_while(|r| match r {
            Row::Sub(g, v) => Some((g, text(&v))),
            _ => None,
        })
        .collect();
    let list: Vec<_> = (card_groups(h.analyses(), "").into_iter())
        .map(|(g, v)| {
            let v = v.iter().map(|a| format!("+ {}", a.1)).collect::<Vec<_>>();
            (g.to_string(), v)
        })
        .collect();
    assert!(list.len() > 3);
    assert_eq!(list, menu);
    assert!(card_groups(h.analyses(), "non-sequential").is_empty());
}

/// 見本は種類の間に区切りを置き、系のファイルはフォルダの名前で出す
#[test]
fn samples_are_grouped() {
    let v = text(&rows(&fake(), Menu::File));
    let at = v.iter().position(|l| l == "> Samples").unwrap();
    let want = [
        "  # Systems built from elements (open with their elements)",
        "  a",
        "  ---",
        "  b",
        "  ---",
        "  A0",
    ];
    assert_eq!(v[at + 1..at + 1 + want.len()], want);
}

/// 画面に無い操作の行を除くと、空の下のメニュー・見出しと、続く区切り・端の区切りも消える
#[test]
fn prune_leaves_no_empty_groups() {
    let h = fake();
    let has = |c: &Cmd| {
        matches!(
            c,
            Cmd::New | Cmd::Save(false) | Cmd::Plane(_) | Cmd::Theme(_)
        )
    };
    let cut = |m, own: &[Own]| text(&prune(rows(&h, m), &has, own));
    // 最近のファイルが無いことは出す
    let want = [
        "New (Ctrl+N)",
        "> Recent files",
        "  # (none)",
        "---",
        "Save (Ctrl+S)",
    ];
    assert_eq!(cut(Menu::File, &[]), want);
    assert!(cut(Menu::Run, &[]).is_empty());
    let view = cut(Menu::View, &[]);
    assert_eq!(view[..3], ["# Layout", "YZ", "*XZ"]);
    assert!(!view.iter().any(|l| l.contains("Accent")), "{view:?}");
    let view = cut(Menu::View, &[Own::Accent]);
    assert_eq!(view[view.len() - 2..], ["  # Accent color", "  <Accent>"]);
}

/// 長いパスは親のフォルダとファイルの名前だけ（区切りは元のまま）
#[test]
fn recent_files_are_short() {
    for (path, want) in [
        (r"D:\work\refs\A0\system.zmx", r"…\A0\system.zmx"),
        ("/home/x/A0/system.zmx", "…/A0/system.zmx"),
        ("A0/system.zmx", "A0/system.zmx"),
        ("system.zmx", "system.zmx"),
    ] {
        assert_eq!(recent_label(path), want);
    }
}

/// パレットの行の名前（打った字 `q`、カタログの品 `parts`）
fn palette(h: &Fake, q: &str, has: impl Fn(&Cmd) -> bool) -> Vec<(String, Cmd)> {
    let mut found = Found::default();
    let parts = [("Acme", "X-AB100"), ("Acme", "AB100-A"), ("Other", "ZZ9")];
    let names = || vec!["1.t".into(), "1.r1".into(), "2.t".into()];
    found.look_up(q, 0, parts.into_iter(), names);
    let v = items(h, q, &found, Vec::new(), |c| has(&c).then_some(c));
    v.into_iter().map(|i| (i.label, i.cmd)).collect()
}

/// メニューの項目は上の名前を付け、押せない項目は出さない。今の文書を捨てる操作には印
#[test]
fn the_palette_reads_the_menus() {
    let h = fake();
    let v = palette(&h, "", |_| true);
    let find = |l: &str| v.iter().find(|x| x.0 == l).map(|x| x.1.clone());
    assert_eq!(find("Theme: Dark"), Some(Cmd::Theme(Mode::Dark)));
    assert_eq!(find("Undo (Ctrl+Z)"), Some(Cmd::Undo(true, 1)));
    assert_eq!(find("Redo (Ctrl+Y)"), None);
    assert!(v.iter().any(|x| x.0.starts_with("Element: L2")), "{v:?}");
    // タブが 1 つなら次のタブは無い
    let next = "Open documents: Next tab (Ctrl+Tab)";
    assert_eq!(find(next), None);
    assert_eq!(find("Open documents: a.zmx"), Some(Cmd::GoTab(7)));
    let mut two = fake();
    two.docs.push("● b.zmx".into());
    let v = palette(&two, "", |_| true);
    let find2 = |l: &str| v.iter().find(|x| x.0 == l).map(|x| x.1.clone());
    assert_eq!(find2(next), Some(Cmd::CycleTab(false)));
    assert_eq!(find2("Open documents: ● b.zmx"), Some(Cmd::GoTab(8)));
    let want = ["*a.zmx", "● b.zmx", "---", "Next tab (Ctrl+Tab)"];
    assert_eq!(text(&doc_rows(&two))[..4], want);
    let all = items(&h, "", &Found::default(), Vec::new(), Some);
    let danger: Vec<&Cmd> = all.iter().filter(|i| i.danger).map(|i| &i.cmd).collect();
    assert!(danger.contains(&&Cmd::New) && !danger.contains(&&Cmd::NewTab));
    // 画面に無い操作は出ない
    let v = palette(&h, "", |c| matches!(c, Cmd::Theme(_)));
    assert_eq!(v.len(), 3, "{v:?}");
}

/// 「焦点」でも、名前に焦点距離と書いていない焦点距離の項目が見つかる（英語の語と今の言語の「焦点距離」で探す）
#[test]
fn the_palette_finds_the_focal_length() {
    let h = fake();
    let all = items(&h, "", &Found::default(), Vec::new(), Some);
    let hits = lensbench_gui_base::palette::order(&all, "focal length", &[]);
    let has = |f: &dyn Fn(&Cmd) -> bool| hits.iter().any(|i| f(&i.cmd));
    assert!(has(&|c| *c == Cmd::Card("info".into())), "{hits:?}");
    assert!(has(&|c| *c == Cmd::Card("cardinal".into())));
    assert!(has(
        &|c| matches!(c, Cmd::Show(p) if *p == Panel::Run(RunKind::Zoom))
    ));
    assert!(!has(&|c| *c == Cmd::Card("spot".into())));
}

/// パラメータは点を打ってから名前で探し、「=」の後の数で値を変える。数でなければ見るだけ
#[test]
fn the_palette_finds_parameters() {
    let h = fake();
    let params = |q: &str| -> Vec<Cmd> {
        let is = |c: &Cmd| matches!(c, Cmd::SetParam(..) | Cmd::ShowParam(_));
        palette(&h, q, is).into_iter().map(|x| x.1).collect()
    };
    let show = |n: &str| Cmd::ShowParam(n.into());
    assert_eq!(params("1.T"), [show("1.t")]);
    assert_eq!(params("1."), [show("1.t"), show("1.r1")]);
    assert_eq!(params("1.t = -2.5 "), [Cmd::SetParam("1.t".into(), -2.5)]);
    for q in ["1.t =", "1.t = inf"] {
        assert_eq!(params(q), [show("1.t")], "{q}");
    }
    for q in ["1", "1. = 5", "a 1.t"] {
        assert!(params(q).is_empty(), "{q}");
    }
}

/// 品番の頭から合う品が先。メーカーの名前と品番の一部でも引ける。短い字では探さない
#[test]
fn the_palette_finds_parts_by_number() {
    let h = fake();
    let find = |q: &str| -> Vec<String> {
        let v = palette(&h, q, |c| matches!(c, Cmd::AddPart(..)));
        let part = |c| match c {
            Cmd::AddPart(_, p) => p,
            _ => unreachable!(),
        };
        v.into_iter().map(|x| part(x.1)).collect()
    };
    assert_eq!(find("ab100"), ["AB100-A", "X-AB100"]);
    assert_eq!(find("acme x-"), ["X-AB100"]);
    assert!(find("ab").is_empty());
}

/// レンズでない要素は「カタログの品と差し替え」を押せず、理由と代わりの手順を言う。レンズでは押せる
#[test]
fn replacing_an_element_that_is_not_a_lens_says_why() {
    let mut f = fake();
    let item = |f: &Fake| {
        let all = f.picked_acts();
        let it = all.into_iter().find(|i| i.act == node::NodeAct::Swap);
        it.map(|i| (i.on, i.tip.to_string())).unwrap()
    };
    let (on, how) = item(&f);
    assert!(on && how.contains("press Replace"), "{how}");
    let v =
        json!({"type": "surfaces", "id": "S", "surfaces": [{"action": {"paraxial": {"f": 25}}}]});
    f.p.blocks[0] = serde_json::from_value(v).unwrap();
    f.sel.choose(Pick::Element("S".into()));
    let (on, why) = item(&f);
    assert!(
        !on && why.starts_with("Only a lens can be replaced."),
        "{why}"
    );
}

/// ロックした要素の説明は、中身だけのロックなら変えられるものを、位置もロックしたなら後ろの間隔も変えられないことを書く
#[test]
fn a_locked_element_says_what_can_still_change() {
    let h = fake();
    let tip = |locked: bool, place: bool| {
        let mut v = GuiView::default();
        v.set_lock("L1", locked, place);
        let tree = Tree::build(&h.p, &v, &DocView::build(&h.p, None, &v));
        let n = (tree.nodes.iter()).find(|n| n.what == What::Element("L1".into()));
        node::lock_tip(n.unwrap())
    };
    assert!(tip(false, false).is_empty());
    let (only, both) = (tip(true, false), tip(true, true));
    assert!(only[0].contains("L1") && only[0] == both[0]);
    let can = "Its position, direction and the gap after can still change";
    assert_eq!(only[1], tr(can));
    assert_eq!(both[1], tr("Its position and the gap after are locked too"));
}
