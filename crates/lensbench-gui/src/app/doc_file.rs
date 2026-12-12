//! 組合せの保存の形（文書モデル段階 4）: ファイルはブロック本体が元。`gui` の欄には見る状態
//! （`gui.view`: ロックした要素・今の状態・多重構成の表の見え方）とパネルの設定だけを残し、開くときは
//! ブロックから組合せを作る

use super::*;
use lensbench_combo::sys_parts::SysParts;

/// 組合せを書くプロジェクト（ブロックと `gui.view`）
pub(crate) fn project_file(c: &Combo) -> Value {
    let mut v = c.project();
    crate::state_table::picks_to_states(c, &mut v);
    let view = view_of(c);
    if !view.is_empty() {
        v["gui"] = json!({ "view": view });
    }
    v
}

/// 作業の状態（eframe の保存）に組合せを書く形: プロジェクトと `gui.view`（[`project_file`]）。組合せ自身の
/// 直列化は持たない。読めない（前の版の形など）ときは空の組合せ
pub(crate) mod stored {
    use super::*;
    use serde::{Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(c: &Combo, s: S) -> Result<S::Ok, S::Error> {
        project_file(c).serialize(s)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Combo, D::Error> {
        Ok(read(&Value::deserialize(d)?).unwrap_or_default())
    }

    /// 書いた形 v から組合せに戻す（見え方も）
    pub(crate) fn read(v: &Value) -> Option<Combo> {
        let mut c = Combo::from_project(v, Path::new("")).ok()?;
        apply_view(&mut c, v.get("gui"));
        Some(c)
    }

    /// [`stored`] の Option 版
    pub(crate) mod opt {
        use super::*;

        pub(crate) fn serialize<S: Serializer>(c: &Option<Combo>, s: S) -> Result<S::Ok, S::Error> {
            c.as_ref().map(project_file).serialize(s)
        }

        pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
            d: D,
        ) -> Result<Option<Combo>, D::Error> {
            Ok(Option::<Value>::deserialize(d)?.and_then(|v| read(&v)))
        }
    }
}

/// 組合せの文書（型つきのプロジェクト。多重構成の表の行は状態のピックアップに戻す）
pub(crate) fn doc_of(c: &Combo) -> Result<lensbench_project::Project, String> {
    let rows = !c.mc_picks.is_empty()
        || c.all()
            .iter()
            .any(|l| c.get(l).is_some_and(|p| !p.mc_picks().is_empty()));
    if !rows {
        return c.to_project();
    }
    let mut v = c.project();
    crate::state_table::picks_to_states(c, &mut v);
    serde_json::from_value(v).map_err(|e| e.to_string())
}

/// 組合せの見え方（`gui.view`。ロック・今の状態・多重構成の表の注記と並び・状態だけの値を使うと選んだ状態）
pub(crate) fn view_of(c: &Combo) -> Map<String, Value> {
    let mut view = Map::new();
    let (mut locked, mut place) = (Vec::new(), Vec::new());
    for (loc, id) in c.ids_all() {
        let Some(p) = c.get(&loc) else { continue };
        if p.locked() {
            locked.push(Value::from(id.clone()));
        }
        if p.lock_place() {
            place.push(Value::from(id));
        }
    }
    if !locked.is_empty() {
        view.insert("locked".into(), locked.into());
    }
    if !place.is_empty() {
        view.insert("lock_place".into(), place.into());
    }
    if let Some(s) = &c.state {
        view.insert("state".into(), s.clone().into());
    }
    if !c.mc_comments.is_empty() {
        view.insert("mc_comments".into(), json!(c.mc_comments));
    }
    let order = crate::state_table::order_json(c);
    if !order.is_empty() {
        view.insert("mc_order".into(), json!(order));
    }
    if !c.sys_own().is_empty() {
        view.insert("sys_own".into(), json!(c.sys_own()));
    }
    view
}

/// 開いたプロジェクトの `gui.view` を、ブロックから作った組合せに戻す
pub(crate) fn apply_view(c: &mut Combo, gui: Option<&Value>) {
    // 状態のピックアップ（states[].picks）を表の行に戻す
    crate::state_table::picks_from_states(c);
    if let Some(view) = gui.and_then(|g| g.get("view")).and_then(Value::as_object) {
        set_view(c, view);
    }
}

/// 組合せの見え方を view（[`view_of`] の形）にする。view に無い項目は既定に戻す（元に戻すの段が見え方ごと戻す）
pub(crate) fn set_view(c: &mut Combo, view: &Map<String, Value>) {
    let has = |k: &str, id: &str| {
        view.get(k)
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(id)))
    };
    c.mc_comments = view
        .get("mc_comments")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    c.mc_rank.clear();
    for loc in c.all() {
        if let Some(p) = c.get_mut(&loc) {
            p.mc_rank_mut().clear();
        }
    }
    if let Some(v) = view.get("mc_order") {
        let v: Vec<(Option<String>, String)> =
            serde_json::from_value(v.clone()).unwrap_or_default();
        crate::state_table::order_from_json(c, &v);
    }
    for (loc, id) in c.ids_all() {
        let (l, pl) = (has("locked", &id), has("lock_place", &id));
        if let Some(p) = c.get_mut(&loc) {
            p.set_locked(l);
            p.set_lock_place(pl);
        }
    }
    c.state = view
        .get("state")
        .and_then(Value::as_str)
        .filter(|s| c.has_state(s))
        .map(str::to_string);
    let own = view
        .get("sys_own")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| c.has_state(s))
        .map(str::to_string)
        .collect();
    c.set_sys_own(own);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 保存の形からブロックで組合せに戻すと、見る状態も戻る
    #[test]
    fn view_round_trip() {
        let mut c = Combo::default();
        let mut a = combo::Pick::new(combo::ElemKind::Plate);
        a.set_locked(true);
        let mut b = combo::Pick::catalog_mirror(lensbench_project::PartSource::Catalog(
            lensbench_project::PartRef {
                vendor: "TH".into(),
                part: "CM254-100".into(),
            },
        ));
        b.set_lock_place(true);
        c.set_elems(vec![a, b]);
        c.set_state_names(&["near"]);
        c.state = Some("near".into());
        // 状態だけの値を使うと選んだ（まだ基本と同じ値の）状態も残る
        c.set_state_has_sys("near", true);
        c.mc_rank = [("stop".to_string(), 0), ("comment:0".to_string(), 1)].into();
        *c.elem_mut(1).mc_rank_mut() = [("air".to_string(), 2)].into();
        let v = project_file(&c);
        assert!(v.pointer("/gui/combo").is_none());
        // GUI が書くプロジェクトファイルにも形式の印と版が付く
        assert_eq!(v["format"], lensbench_project::PROJECT_FORMAT);
        assert_eq!(
            v["format_version"],
            lensbench_project::PROJECT_FORMAT_VERSION
        );
        let mut d = Combo::from_project(&v, std::path::Path::new("")).unwrap();
        apply_view(&mut d, v.get("gui"));
        assert_eq!(
            d.elems()
                .iter()
                .map(|p| (p.locked(), p.lock_place()))
                .collect::<Vec<_>>(),
            [(true, false), (false, true)]
        );
        assert_eq!(
            (d.elems()[1].part_vendor(), d.elems()[1].part_no()),
            ("TH", "CM254-100")
        );
        assert_eq!(d.state.as_deref(), Some("near"));
        assert!(d.state_has_sys("near"));
        // 多重構成の表で入れ替えた行の並びも戻る
        assert_eq!(d.mc_rank, c.mc_rank);
        assert_eq!(d.elems()[1].mc_rank(), c.elems()[1].mc_rank());
    }

    /// プロジェクトの状態のピックアップ（states[].picks）は多重構成の行のピックアップになり、保存で状態に戻る。
    /// 行にできないもの（ほかの要素の行を元にするもの）も組合せに残って戻る
    #[test]
    fn state_picks_round_trip() {
        let c = {
            let mut c0 = Combo::with_elems(vec![
                combo::Pick::new(combo::ElemKind::Plate),
                combo::Pick::new(combo::ElemKind::Plate),
            ]);
            c0.set_state_names(&["A", "B"]);
            c0
        };
        let mut v = project_file(&c);
        let ids: Vec<String> = v["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|b| b["type"] == "lens")
            .filter_map(|b| b["id"].as_str().map(str::to_string))
            .collect();
        let (id, id2) = (ids[0].clone(), ids[1].clone());
        let picks = json!([
            {"to": {"block": id, "item": "decenter/1"}, "from": "A", "scale": 2.0},
            {"to": {"block": id, "surface": 1, "field": "radius"}, "offset": 0.5},
            {"to": {"system": "wavelengths/0/um"}, "from": "A"},
            {"to": {"system": "fields/weights/0"}, "from": "A"},
            {"to": {"block": id2, "surface": 1, "field": "radius"}, "src": {"block": id, "surface": 1, "field": "radius"}},
            {"to": {"system": "wavelengths/1/um"}, "src": {"block": id, "item": "decenter/0"}}
        ]);
        let st = v["states"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|s| s["name"] == "B")
            .unwrap();
        st["picks"] = picks.clone();
        let mut d = Combo::from_project(&v, std::path::Path::new("")).unwrap();
        apply_view(&mut d, None);
        assert_eq!(d.mc_picks.len(), 2);
        assert_eq!(d.elems()[0].mc_picks().len(), 2);
        // ほかの要素の行を元にするもの（2 つ）は組合せに残る
        assert_eq!(d.state_picks("B").len(), 2);
        let w = project_file(&d);
        let got = w["states"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "B")
            .unwrap()["picks"]
            .clone();
        let mut got: Vec<String> = got
            .as_array()
            .unwrap()
            .iter()
            .map(Value::to_string)
            .collect();
        let mut want: Vec<String> = picks
            .as_array()
            .unwrap()
            .iter()
            .map(Value::to_string)
            .collect();
        got.sort();
        want.sort();
        assert_eq!(got, want);
        assert!(w.pointer("/gui/view/mc_picks").is_none(), "{w}");
        // 文書（正）にも表の行が状態のピックアップとして入る
        let doc = serde_json::to_value(doc_of(&d).unwrap()).unwrap();
        let b = doc["states"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "B")
            .unwrap();
        assert_eq!(b["picks"].as_array().map(Vec::len), Some(6), "{doc}");
        // 画面の文書の正（serve・操作の記録が読む）も同じ（前は表の行を落としていた）
        let mut cd = crate::combo_doc::ComboDoc::new(d.clone());
        let t = serde_json::to_value(cd.truth().unwrap()).unwrap();
        let b = t["states"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "B")
            .unwrap();
        assert_eq!(b["picks"].as_array().map(Vec::len), Some(6), "{t}");
    }

    /// 要素の種類ごとに、保存の形に書いて開き直すと元の組合せに戻る（id は付く）
    #[test]
    fn each_kind_round_trips() {
        use combo::{ApShape, ElemKind, Pick};
        let mut picks = Vec::new();
        // 後の空気を 2 mm にする要素の番号
        let mut short = Vec::new();
        for k in [
            ElemKind::Lens,
            ElemKind::Plate,
            ElemKind::Mirror,
            ElemKind::Stop,
            ElemKind::Surfaces,
        ] {
            picks.push(Pick::new(k));
        }
        for (i, ap) in [
            ApShape::Circle,
            ApShape::Rect,
            ApShape::Ellipse,
            ApShape::Obscuration,
            ApShape::Spider,
        ]
        .into_iter()
        .enumerate()
        {
            // 形ごとに使う欄だけ変える（ほかの形の欄はブロックに書かない）
            let mut p = Pick::new(ElemKind::Aperture);
            let mut a = combo::ApData {
                shape: ap,
                ..combo::ApData::DEFAULT
            };
            let mut semi = 0.0;
            match ap {
                ApShape::Circle | ApShape::Obscuration => (semi, a.min) = (3.0 + i as f64, 1.0),
                ApShape::Rect | ApShape::Ellipse => a.half = [2.0 + i as f64, 1.5],
                ApShape::Spider => (semi, a.spider_width, a.spider_arms) = (6.0, 0.4, 3),
            }
            p.set_ap(a, semi, [0.5, -0.25]);
            short.push(picks.len());
            picks.push(p);
        }
        // OFF の開口（詰める・空気で残す）
        for off_air in [false, true] {
            let mut p = Pick::new(ElemKind::Aperture);
            p.set_on(false);
            p.set_off_air(off_air);
            p.set_ap(p.ap(), p.ap_semi(), [0.3, 0.0]);
            picks.push(p);
        }
        let mut cat = Pick::catalog_mirror(lensbench_project::PartSource::Catalog(
            lensbench_project::PartRef {
                vendor: "TH".into(),
                part: "CM254-100".into(),
            },
        ));
        cat.set_locked(true);
        picks.push(cat);
        let mut c = Combo::with_elems(picks);
        for i in short {
            c.set_air_after(i, 2.0);
        }
        let v = project_file(&c);
        let mut d = Combo::from_project(&v, std::path::Path::new("")).unwrap();
        apply_view(&mut d, v.get("gui"));
        for i in 0..d.elems().len() {
            d.elem_mut(i).id_mut().clear();
            d.set_air_id_at(&[i], "");
        }
        for (k, (a, b)) in c.elems().iter().zip(d.elems()).enumerate() {
            assert_eq!(a, b, "{k}");
        }
        assert_eq!(c, d);
    }
}
