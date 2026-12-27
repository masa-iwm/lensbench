//! 組合せの群: 名前の一覧・欄の補完の候補と、レンズデータの表から群にする・群を解除する操作。
//! 群は文書のブロックの並びの中の群のブロック（入れ子も）で持つ。群は BS の 1 つの腕（同じ並び）の中に閉じる

use lensbench_project::doc_ops::DocOp;
use lensbench_project::value_at::ValueAt;
use lensbench_project::{Project, State};

use crate::doc_edit::find_block;
use crate::doc_view::{DocGroup, DocView};
use crate::gui_view::GuiView;
use crate::i18n::{tr, trf};

/// 欄の文字（外から内を `/` で区切る）を群の道に
pub fn group_path_of(text: &str) -> Vec<String> {
    text.split('/')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 群の名前に使えるか（空・`/` を含む名前は使えない）
pub(crate) fn name_ok(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err(tr("Enter a group name").into());
    }
    if name.contains('/') {
        return Err(tr("A group name cannot contain /").into());
    }
    Ok(())
}

/// 解除できる群（要素の名前と同じ名前は群にしない）の名前と、解除で消える役割・置き方の説明
pub fn groups(view: &DocView, states: &[State]) -> Vec<(String, Option<String>)> {
    let ids = view.ids();
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    for g in view.groups() {
        if ids.contains(&g.id) || out.iter().any(|(n, _)| *n == g.id) {
            continue;
        }
        out.push((g.id.clone(), group_settings(g, states)));
    }
    out
}

/// 群 g を解除すると消える役割と置き方（移動・偏心・チルト・OFF）。状態 states が `set` かピックアップで決めるものは、状態の数
fn group_settings(g: &DocGroup, states: &[State]) -> Option<String> {
    let mut v: Vec<String> = Vec::new();
    if !g.role.is_empty() {
        v.push(trf("role {}", &[&g.role]));
    }
    if g.shift != 0.0 {
        v.push(trf("shift {} mm", &[&g.shift]));
    }
    let [dx, dy] = g.place.decenter;
    if [dx, dy] != [0.0; 2] {
        v.push(trf("decenter {}, {} mm", &[&dx, &dy]));
    }
    let [tx, ty, tz] = g.place.tilt;
    if [tx, ty, tz] != [0.0; 3] {
        v.push(trf("tilt {}, {}, {}°", &[&tx, &ty, &tz]));
    }
    if !g.place.on {
        v.push(tr("OFF").to_string());
    }
    let count = |key: &str| {
        let picked = |to: &ValueAt| match to {
            // 並びの 1 つ（`decenter/0`）も
            ValueAt::Item(x) => x.block == g.id && x.item.split('/').next() == Some(key),
            _ => false,
        };
        let sets = |s: &&State| {
            s.set.get(&g.id).is_some_and(|x| x.get(key).is_some())
                || s.picks.iter().any(|p| picked(&p.to))
        };
        states.iter().filter(sets).count()
    };
    for key in ["shift", "decenter", "tilt", "on"] {
        let k = count(key);
        if k == 0 {
            continue;
        }
        v.push(match key {
            "shift" => trf("shift in {} states", &[&k]),
            "decenter" => trf("decenter in {} states", &[&k]),
            "tilt" => trf("tilt in {} states", &[&k]),
            _ => trf("ON/OFF in {} states", &[&k]),
        });
    }
    (!v.is_empty()).then(|| v.join(", "))
}

/// 操作 `ops` で文書 `a` が `b` になって無くなった群のうち、置き方か状態の値を持っていたものの名前と、一緒に消えたもの
/// （最後の中身を外へ引く・消す・群を解くと、状態の表のその群の行も消える）
pub(crate) fn lost_groups(ops: &[DocOp], a: &Project, b: &Project) -> Vec<(String, String)> {
    let takes = |o: &DocOp| matches!(o, DocOp::RemoveBlock { .. } | DocOp::Ungroup { .. });
    if !ops.iter().any(takes) {
        return Vec::new();
    }
    let renamed = |id: &str| {
        let of = |o: &DocOp| matches!(o, DocOp::RenameBlock { block, .. } if block == id);
        ops.iter().any(of)
    };
    let v = DocView::build(a, None, &GuiView::default());
    (groups(&v, &a.states).into_iter())
        .filter(|(id, _)| find_block(&b.blocks, id).is_none() && !renamed(id))
        .filter_map(|(id, what)| Some((id, what?)))
        .collect()
}
