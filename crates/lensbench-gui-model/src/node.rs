//! 構造の木の物（要素・光束・光源・機構部品・仕上げ）への操作の一覧と、木の行の名前・案内。木の右クリック・プロパティの
//! 「…」・「編集」のメニュー・パレットが同じ一覧を使う。操作を当てるのは画面の側

use lensbench_docedit::beam_doc::move_light_ops;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem_doc::{can_reverse, group_refusal, reverse_refusal};
use lensbench_docedit::fig_edit::duplicate_edits;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::selection::Pick;
use lensbench_docedit::selection::Selection;
use lensbench_docedit::tree::{reach, Node, Tree, What};
use lensbench_docedit::tree_move::{group_marked_ops, merge_marked_ops, remove_marked_ops};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;
use std::borrow::Cow;

/// 物への操作
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeAct {
    /// 面をレンズデータの表に出す
    Surfaces,
    Lock,
    /// 名前を変える欄を出す
    Rename,
    Reverse,
    /// 同じ並びの前（-1）・後（1）の物と入れ替える
    Move(i32),
    /// ユーザーカタログに保存する
    Save,
    /// カタログの品と差し替える（部品のパネルを出す）
    Swap,
    /// 写しを後ろに足す
    Duplicate,
    /// 選んだ要素（集めた要素の全部）を 1 つの群にする
    Group,
    /// 選び集めた要素を 1 つの面の並びにまとめる
    Merge,
    /// 群を解く
    Ungroup,
    Remove,
}

/// 物への操作の一覧の 1 行
#[derive(Clone, Debug, PartialEq)]
pub struct NodeItem {
    pub act: NodeAct,
    pub label: &'static str,
    /// 説明（無ければ空）
    pub tip: Cow<'static, str>,
    pub on: bool,
    /// 印（ロック）
    pub check: Option<bool>,
    /// 前に区切り
    pub sep: bool,
}

impl NodeItem {
    fn new(act: NodeAct, label: &'static str, on: bool) -> NodeItem {
        NodeItem {
            act,
            label,
            tip: "".into(),
            on,
            check: None,
            sep: false,
        }
    }

    fn tip(self, tip: impl Into<Cow<'static, str>>) -> NodeItem {
        NodeItem {
            tip: tip.into(),
            ..self
        }
    }

    fn sep(self) -> NodeItem {
        NodeItem { sep: true, ..self }
    }
}

/// 並びの要素に今できる操作
struct ElementCan {
    locked: bool,
    reverse: bool,
    /// 反転できない理由
    no_reverse: Option<String>,
    earlier: bool,
    later: bool,
    swap: bool,
    duplicate: bool,
    /// 群にできない理由
    no_group: Option<String>,
    remove: bool,
}

fn swap_item(on: bool) -> NodeItem {
    let name = tr("Replace from the catalog…");
    NodeItem::new(NodeAct::Swap, name, on).tip(tr(
        "Shows the Parts panel: choose a part there and press Replace",
    ))
}

/// 状態への操作の一覧（状態の表の見出しの右クリックと同じ名前）
fn state_acts() -> Vec<NodeItem> {
    vec![
        rename_item(true),
        NodeItem::new(NodeAct::Remove, tr("Remove"), true).sep(),
    ]
}

fn rename_item(on: bool) -> NodeItem {
    NodeItem::new(NodeAct::Rename, tr("Rename…"), on).tip(tr(
        "Everything that refers to it by name follows (states, variables, mechanical parts, …)",
    ))
}

/// 要素への操作の一覧（要素を選んでいなければ全部押せない）
fn element_acts(can: Option<ElementCan>) -> Vec<NodeItem> {
    let on = |f: fn(&ElementCan) -> bool| can.as_ref().is_some_and(f);
    let mut lock = NodeItem::new(NodeAct::Lock, tr("Lock"), can.is_some()).sep();
    lock.check = can.as_ref().map(|c| c.locked);
    vec![
        NodeItem::new(
            NodeAct::Surfaces,
            tr("Show the surfaces in the lens data"),
            can.is_some(),
        ),
        rename_item(can.is_some()),
        lock,
        NodeItem::new(NodeAct::Reverse, tr("Reverse"), on(|c| c.reverse)).tip(
            (can.as_ref())
                .and_then(|c| c.no_reverse.clone())
                .unwrap_or_default(),
        ),
        NodeItem::new(NodeAct::Move(-1), tr("Earlier"), on(|c| c.earlier)),
        NodeItem::new(NodeAct::Move(1), tr("Later"), on(|c| c.later)),
        NodeItem::new(NodeAct::Save, tr("Save to catalog…"), can.is_some())
            .tip(tr(
                "Save this element (or a range) as an item of a user catalog",
            ))
            .sep(),
        match on(|c| c.swap) || can.is_none() {
            true => swap_item(can.is_some()),
            // レンズでない要素: 押せない理由と、代わりの手順
            false => swap_item(false).tip(tr(
                "Only a lens can be replaced. To use a catalog part here, add it after this element, then remove this element",
            )),
        },
        NodeItem::new(NodeAct::Duplicate, tr("Duplicate"), on(|c| c.duplicate)),
        group_item(
            on(|c| c.no_group.is_none()),
            can.as_ref().and_then(|c| c.no_group.clone()),
        ),
        NodeItem::new(NodeAct::Remove, tr("Remove"), on(|c| c.remove)),
    ]
}

fn group_item(on: bool, no: Option<String>) -> NodeItem {
    let tip = tr("Puts the selected elements in a new group (Ctrl+click or Shift+click in the tree selects several)");
    let item = NodeItem::new(NodeAct::Group, tr("Make group"), on);
    match no {
        Some(why) => item.tip(why),
        None => item.tip(tip),
    }
}

/// 木で選び集めた要素・群 `ids` への操作の一覧
pub fn marked_acts(p: &Project, v: &GuiView, ids: &[String]) -> Vec<NodeItem> {
    let no = remove_marked_ops(p, v, ids).err();
    let remove = NodeItem::new(NodeAct::Remove, tr("Remove"), no.is_none());
    let merge = merge_marked_ops(p, v, ids).err();
    let tip = tr("Turns the selected elements and the gaps between them into one surface list (the system stays the same)");
    vec![
        match group_marked_ops(p, ids) {
            Ok(_) => group_item(true, None),
            Err(why) => group_item(false, Some(why)),
        },
        NodeItem::new(
            NodeAct::Merge,
            tr("Merge into one element"),
            merge.is_none(),
        )
        .tip(merge.unwrap_or_else(|| tip.into())),
        remove.tip(no.unwrap_or_default()),
    ]
}

/// 選び集めた要素・群 `ids` に操作 `a` を当てる操作と、当てた後に選ぶ物。1 つずつにしか効かない操作は誤り
pub fn marked_ops(
    p: &Project,
    v: &GuiView,
    ids: &[String],
    a: NodeAct,
) -> Result<(Vec<DocOp>, Option<Pick>), String> {
    match a {
        NodeAct::Group => group_marked_ops(p, ids).map(|(ops, g)| (ops, Some(Pick::Group(g)))),
        NodeAct::Merge => {
            merge_marked_ops(p, v, ids).map(|(ops, id)| (ops, Some(Pick::Element(id))))
        }
        NodeAct::Remove => remove_marked_ops(p, v, ids).map(|ops| (ops, None)),
        _ => Err(tr("Several elements are selected: select one to do this").to_string()),
    }
}

/// 木の行 `n` の物への操作の一覧（操作の無い物は空）。`rows` は文書 `p` の今の経路の並び、`state` は今の状態
pub fn acts(p: &Project, rows: &DocView, state: Option<&str>, n: &Node) -> Vec<NodeItem> {
    match &n.what {
        What::Element(id) => {
            let Some(at) = rows.rows.iter().position(|r| r.id == *id) else {
                return Vec::new();
            };
            let turns = can_reverse(p, state, id);
            element_acts(Some(ElementCan {
                locked: rows.locked(at),
                reverse: turns && !rows.fixed(at),
                no_reverse: (!turns).then(|| reverse_refusal(p, state, id)).flatten(),
                earlier: !rows.fixed(at) && rows.can_swap(at, -1),
                later: !rows.fixed(at) && rows.can_swap(at, 1),
                swap: rows.lens_like(at),
                duplicate: duplicate_edits(p, rows, at).is_some(),
                no_group: group_marked_ops(p, std::slice::from_ref(id)).err(),
                remove: !rows.fixed(at),
            }))
        }
        What::Group(id) => {
            let locked = locked_in(p, rows, id)
                .map(|x| lensbench_gui_base::i18n::trf("{} is locked", &[&x]));
            let why = group_refusal(p, state, id).or(locked);
            let no = group_marked_ops(p, std::slice::from_ref(id)).err();
            vec![
                rename_item(true),
                NodeItem::new(NodeAct::Reverse, tr("Reverse"), why.is_none())
                    .tip(why.unwrap_or_default()),
                group_item(no.is_none(), no).sep(),
                NodeItem::new(NodeAct::Ungroup, tr("Ungroup"), true),
            ]
        }
        What::Mech(_) => vec![
            NodeItem::new(NodeAct::Reverse, tr("Reverse"), true),
            swap_item(true),
            NodeItem::new(NodeAct::Remove, tr("Remove"), true),
        ],
        w @ (What::Beam(_) | What::Source(_)) => {
            let can = |dir| move_light_ops(p, w, dir).is_some();
            vec![
                NodeItem::new(NodeAct::Move(-1), tr("Earlier"), can(-1)),
                NodeItem::new(NodeAct::Move(1), tr("Later"), can(1)),
                NodeItem::new(NodeAct::Duplicate, tr("Duplicate"), true).sep(),
                NodeItem::new(NodeAct::Remove, tr("Remove"), true),
            ]
        }
        What::State(Some(_)) => state_acts(),
        What::Finish(_) => vec![NodeItem::new(NodeAct::Remove, tr("Remove"), true)],
        _ => Vec::new(),
    }
}

/// 群 `id` の中で、位置もロックした要素の名前（無ければ None）
fn locked_in(p: &Project, rows: &DocView, id: &str) -> Option<String> {
    let ids = lensbench_docedit::doc_edit::group_ids(p, id);
    let k = (0..rows.rows.len()).find(|&k| rows.fixed(k) && ids.contains(&rows.rows[k].id))?;
    Some(rows.label(k))
}

/// 物 `w` を消す前に聞くこと（聞かずに消してよければ None）: 光束が選んでいる光源は、消すと光束の光源が変わる
pub fn ask_remove(p: &Project, w: &What) -> Option<String> {
    let What::Source(id) = w else {
        return None;
    };
    let uses = |b: &&lensbench_project::Beam| b.source.as_ref() == Some(id);
    let beams: Vec<&str> = (p.beams.iter().filter(uses))
        .map(|b| b.name.as_str())
        .collect();
    (!beams.is_empty()).then(|| {
        trf(
            "Beam {} uses light source {}. If you remove it, the beam no longer chooses a light source. Remove it?",
            &[&beams.join(", "), id],
        )
    })
}

/// 物を選んでいないときの一覧: 要素の操作を押せない形で
pub fn no_acts() -> Vec<NodeItem> {
    element_acts(None)
}

/// 操作の欄（右クリック・Shift+F10）のある行
pub fn has_menu(n: &Node) -> bool {
    match n.what {
        What::Element(_) | What::Mech(_) | What::Group(_) => n.on_path,
        What::Beam(_) | What::Source(_) | What::Finish(_) | What::State(Some(_)) => true,
        _ => false,
    }
}

/// 木で選んでいる、操作のある物の行
pub fn picked(tree: &Tree, sel: &Selection) -> Option<usize> {
    (tree.nodes.iter()).position(|n| has_menu(n) && n.selected(sel))
}

/// 行の物の名前（種類の分かる形で）
pub fn name(n: &Node) -> String {
    match &n.what {
        What::State(_) => trf("State {}", &[&n.name]),
        What::Beam(b) => trf("Beam {}", &[b]),
        What::Source(s) => trf("Light source {}", &[s]),
        What::Finish(at) => trf("Surface finish on {}", &[&at.label()]),
        _ => n.name.clone(),
    }
}

/// ロックした要素のホバーの説明: 何を変えられないかと、位置もロックしていなければ、まだ変えられるもの
pub fn lock_tip(n: &Node) -> Vec<String> {
    if !n.locked {
        return Vec::new();
    }
    let what = trf(
        "The contents of {} are locked (surfaces and glass)",
        &[&n.name],
    );
    let also = match n.placed {
        true => tr("Its position and the gap after are locked too"),
        false => tr("Its position, direction and the gap after can still change"),
    };
    vec![what, also.into()]
}

/// 今の経路 v に無い要素・検出器の行 n を選ぼうとしたときの知らせ（選べない理由と、見える光束・状態）。ほかの行は None
pub fn off_path(p: &Project, v: &GuiView, n: &Node) -> Option<String> {
    let (What::Element(id) | What::Detector(id, false)) = &n.what else {
        return None;
    };
    if n.on_path {
        return None;
    }
    let Some(to) = reach(p, v, id) else {
        return Some(no_reach(id));
    };
    let at = match (&to.beam, &to.state) {
        (Some(b), _) => trf("Beam {}", &[b]),
        (None, s) => trf("State {}", &[&s.as_deref().unwrap_or(tr("Base"))]),
    };
    Some(trf(
        "{} is not on the current path. Double-click it to switch to: {}",
        &[id, &at],
    ))
}

/// 要素 id を通る光束・状態が無いときの知らせ
pub fn no_reach(id: &str) -> String {
    trf(
        "No beam or state passes {}: change the BS path to select it",
        &[&id],
    )
}

/// ホバーの案内
pub fn hint(n: &Node) -> Option<&'static str> {
    Some(match &n.what {
        What::Element(_) | What::Detector(..) if !n.on_path => {
            tr("Not on the current path. Double-click to choose a beam or state that passes it")
        }
        What::Element(_) => tr("Double-click to show its surfaces in the lens data"),
        What::State(_) => tr("Click to compute this state"),
        What::Beam(_) => tr("Double-click to compute this beam"),
        _ => return None,
    })
}
