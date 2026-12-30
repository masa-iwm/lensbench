//! 結果のボードの持ち方（`board`）の試験: JSON の行き来、留めた条件、比べる相手と控え、組、系のまとめの並びとの行き来

use lensbench_docedit::board::{
    builtin_sets, fitting_set, is_builtin, pack, place, Board, BoardSet, Card, CardSize, CardView,
    Cell, Compare, Placed, Space, CARD_MIN,
};
use lensbench_docedit::conditions::{Conds, Takes};
use lensbench_project::report_layout::{AnalysisItem, ReportItem, ReportLayout};
use lensbench_project::Project;
use serde_json::{json, Value};

/// 視野・波長も像面も選べる解析
const BOTH: Takes = Takes {
    sel: true,
    image: true,
};

fn board() -> Board {
    let mut b = Board::default();
    let mut c = Card::new("mtf");
    c.analysis.params.insert("max_freq".into(), json!(100.0));
    c.pin = Some(Conds {
        field: 2,
        wave: 0,
        image: None,
    });
    c.size = CardSize::Wide;
    c.view = CardView::Table;
    c.live = false;
    c.look = json!({"log": true});
    b.add(Card::new("spot"));
    b.add(c);
    b.keep("before", json!({"blocks": [], "gui": {"view": {}}}))
        .unwrap();
    b.set_compare(Compare::Keep("before".into())).unwrap();
    b.params = vec!["L1.tx".into(), "L1.ty".into()];
    b
}

#[test]
fn the_board_round_trips_through_json() {
    let b = board();
    let v = b.to_value();
    // 既定の値は書かない。控えは gui を持たない
    assert_eq!(v["cards"][0], json!({"analysis": {"name": "spot"}}));
    assert_eq!(v["cards"][1]["size"], "2x1");
    assert_eq!(v["cards"][1]["view"], "table");
    assert_eq!(v["cards"][1]["live"], false);
    assert_eq!(v["compare"], "before");
    assert_eq!(v["params"], json!(["L1.tx", "L1.ty"]));
    assert!(v["keeps"][0]["project"].get("gui").is_none());
    assert_eq!(Board::from_value(&v).unwrap(), b);
    assert_eq!(Board::default().to_value(), serde_json::Value::Null);
}

#[test]
fn comparing_with_an_open_document_is_not_saved() {
    let mut b = board();
    b.set_compare(Compare::Doc(3)).unwrap();
    assert!(b.to_value().get("compare").is_none());
    b.doc_closed(4);
    assert_eq!(b.compare, Compare::Doc(3));
    b.doc_closed(3);
    assert_eq!(b.compare, Compare::Before);
}

#[test]
fn unknown_keys_and_missing_keeps_are_errors() {
    let e = Board::from_value(&json!({"cards": [], "layout": 1})).unwrap_err();
    assert!(e.contains("layout"), "{e}");
    let e = Board::from_value(&json!({"cards": [{"analysis": {"name": "spot"}, "pinned": 1}]}))
        .unwrap_err();
    assert!(e.contains("card 1") && e.contains("pinned"), "{e}");
    let e = Board::from_value(&json!({"cards": [{"analysis": {"name": "spot", "parms": {}}}]}))
        .unwrap_err();
    assert!(e.contains("card 1") && e.contains("parms"), "{e}");
    // 系のまとめの並びの解析の項目も同じ型なので、中の知らないキーは誤り
    let e = serde_json::from_value::<ReportItem>(
        json!({"kind": "analysis", "name": "spot", "parms": {}}),
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("parms"), "{e}");
    assert!(
        serde_json::from_value::<ReportItem>(json!({"kind": "analysis", "name": "spot"})).is_ok()
    );
    // 重ねない選びも残る（変更前は既定なので書かない）
    let mut off = Board::default();
    off.set_compare(Compare::Off).unwrap();
    assert_eq!(off.to_value(), json!({"compare": false}));
    assert_eq!(Board::from_value(&off.to_value()).unwrap(), off);
    assert!(Board::default().to_value().is_null());
    let e = Board::from_value(&json!({"compare": "nope"})).unwrap_err();
    assert!(e.contains("nope"), "{e}");
    let e = Board::from_value(&json!({"keeps": [
        {"name": "a", "project": {}}, {"name": "a", "project": {}}
    ]}))
    .unwrap_err();
    assert!(e.contains("two keeps"), "{e}");
}

#[test]
fn keeps_replace_by_name_and_dropping_the_compared_keep_stops_comparing() {
    let mut b = board();
    b.keep("before", json!({"blocks": [1]})).unwrap();
    assert_eq!(b.keeps.len(), 1);
    assert_eq!(b.keep_of("before").unwrap().project, json!({"blocks": [1]}));
    assert!(b.keep("  ", json!({})).is_err());
    b.drop_keep("before");
    assert!(b.keeps.is_empty());
    assert_eq!(b.compare, Compare::Before);
}

#[test]
fn field_and_wave_in_the_settings_become_the_pin() {
    let mut a = AnalysisItem::new("psf");
    a.params.insert("field".into(), json!(3));
    a.params.insert("wave".into(), json!(2));
    a.params.insert("sampling".into(), json!(64));
    let c = Card::of_item(a.clone(), BOTH);
    assert_eq!(
        c.pin,
        Some(Conds {
            field: 3,
            wave: 2,
            image: None
        })
    );
    assert!(!c.analysis.params.contains_key("field"));
    // 系のまとめへは留めた値を戻す
    assert_eq!(c.report_item(&Conds::default(), BOTH), a);
    // 帯に従うカードは帯の値を入れる。全部（0）は入れない
    let free = Card::new("psf");
    let r = free.report_item(
        &Conds {
            field: 2,
            wave: 0,
            image: None,
        },
        BOTH,
    );
    assert_eq!(r.params.get("field"), Some(&json!(2)));
    assert!(!r.params.contains_key("wave"));
}

#[test]
fn the_board_and_the_report_layout_share_the_analysis_items() {
    let b = board();
    // 並びの解析だけを替え、ほかの節の順は残す。同じ設定の解析の題は引き継ぐ
    let mut base = ReportLayout::with_analyses(&["psf".into()]);
    let mut titled = b.cards[0].report_item(
        &Conds {
            field: 0,
            wave: 1,
            image: None,
        },
        BOTH,
    );
    titled.title = "My spot".into();
    base.items.insert(1, ReportItem::Analysis(titled));
    let l = b.report_layout(
        &base,
        &Conds {
            field: 0,
            wave: 1,
            image: None,
        },
        |_| BOTH,
    );
    let ana: Vec<&AnalysisItem> = l
        .items
        .iter()
        .filter_map(|x| match x {
            ReportItem::Analysis(a) => Some(a),
            _ => None,
        })
        .collect();
    assert_eq!(ana.len(), 2);
    assert_eq!(ana[0].name, "spot");
    assert_eq!(ana[0].params.get("wave"), Some(&json!(1)));
    assert_eq!(ana[1].params.get("field"), Some(&json!(2)));
    assert!(!ana[1].params.contains_key("wave"));
    assert_eq!(ana[0].title, "My spot");
    assert!(matches!(l.items[1], ReportItem::Analysis(_)));
    // 要約などの既定の節はそのまま、既定の解析は入らない
    assert_eq!(
        l.items.len(),
        ReportLayout::with_analyses(&[])
            .without_analyses()
            .items
            .len()
            + 2
    );
    // 並びの解析からカードへ
    let back = Board::cards_of_report(&l, |_| BOTH);
    assert_eq!(back.len(), 2);
    assert_eq!(
        back[1].pin,
        Some(Conds {
            field: 2,
            wave: 0,
            image: None
        })
    );
    assert_eq!(back[1].analysis.params.get("max_freq"), Some(&json!(100.0)));
}

#[test]
fn sets_keep_order_and_size() {
    let mut b = board();
    let s = b.to_set(" mine ");
    assert_eq!(s.name, "mine");
    b.move_card(1, 0);
    assert_eq!(b.cards[0].analysis.name, "mtf");
    b.move_card(0, 9);
    assert_eq!(b.cards[0].analysis.name, "mtf");
    b.apply_set(&s);
    assert_eq!(b.cards, s.cards);
    assert_eq!(b.compare, Compare::Keep("before".into()));
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!(BoardSet::from_value(&v).unwrap(), s);
    assert!(BoardSet::from_value(&json!({"name": "", "cards": []})).is_err());
    assert!(BoardSet::from_value(&json!({"name": "x", "order": []})).is_err());
}

/// 最初から持つ組の解析は、どれも登録された解析でカードの図が描ける（系のまとめにも載る）
#[test]
fn builtin_sets_name_real_analyses() {
    let sets = builtin_sets();
    assert_eq!(sets.len(), 4);
    for s in &sets {
        assert!(!s.cards.is_empty());
        for c in &s.cards {
            lensbench_engine::report::check_analysis(&c.analysis.name)
                .unwrap_or_else(|e| panic!("{}: {e}", s.name));
        }
    }
}

/// 帯で視野・波長を選ばない解析の `field`・`wave` は、その解析の引数: 留めた値にせず、レポートの項目に帯の値も足さない
#[test]
fn analyses_without_the_band_keep_their_own_field() {
    let mut a = AnalysisItem::new("coatings");
    a.params.insert("field".into(), Value::from(2));
    let c = Card::of_item(a.clone(), Takes::default());
    assert_eq!(c.pin, None);
    assert_eq!(c.analysis, a);
    assert_eq!(
        c.report_item(
            &Conds {
                field: 1,
                wave: 3,
                image: None
            },
            Takes::default()
        ),
        a
    );
    let l = Board {
        cards: vec![c.clone()],
        ..Default::default()
    }
    .report_layout(
        &ReportLayout::with_analyses(&[]),
        &Conds {
            field: 1,
            wave: 3,
            image: None,
        },
        |_| Takes::default(),
    );
    assert_eq!(Board::cards_of_report(&l, |_| Takes::default()), vec![c]);
}

/// 格子: 並びの順に置き、空いた升に後ろの小さいカードを詰める。列より広いカードは列の数まで
#[test]
fn cards_pack_into_the_grid() {
    use CardSize::{Large, One, Wide};
    let at = |v: &[Cell]| -> Vec<(usize, usize)> { v.iter().map(|c| (c.col, c.row)).collect() };
    let (c, rows) = pack(&[One, Wide, One, Large], 2);
    assert_eq!(at(&c), [(0, 0), (0, 1), (1, 0), (0, 2)]);
    assert_eq!(rows, 4);
    let (c, rows) = pack(&[Large, Wide], 1);
    assert_eq!((c[0].w, c[0].h, c[1].w), (1, 2, 1));
    assert_eq!(rows, 3);
}

/// ボードの置き方: 入る間は高さいっぱい、カードは 320×240 より小さくせず、入らなければ縦に送る。重ならない
#[test]
fn cards_fill_the_board_or_scroll() {
    use CardSize::{Large, One, Wide};
    // 細い区画（既定の幅）: 1 列で高さいっぱい
    let p = place(&[One; 3], 560.0, 1000.0);
    assert!(p.rects.iter().all(|r| r[0] == 0.0 && r[2] == 560.0));
    assert!((p.height - 1000.0).abs() < 0.01, "{p:?}");
    // 1 枚なら全部
    assert_eq!(
        place(&[One], 560.0, 1000.0).rects,
        [[0.0, 0.0, 560.0, 1000.0]]
    );
    // 広い窓: 4 枚を縦長の 4 列でなく 2×2 に
    let p = place(&[One; 4], 1600.0, 900.0);
    assert_eq!(p.rects[1][1], 0.0);
    assert!(p.rects[2][1] > 0.0, "{p:?}");
    // 多すぎれば送る。最小より狭いボードは幅いっぱい
    for (sizes, w) in [
        (vec![One; 9], 340.0),
        (vec![One, Wide, Large, One, Wide], 700.0),
        (vec![One; 5], 200.0),
    ] {
        let p = place(&sizes, w, 600.0);
        assert!(p.height > 600.0, "{p:?}");
        for (i, a) in p.rects.iter().enumerate() {
            assert!(
                a[2] >= CARD_MIN[0].min(w) - 0.01 && a[3] >= CARD_MIN[1],
                "{a:?}"
            );
            assert!(a[0] + a[2] <= w + 0.01 && a[1] + a[3] <= p.height + 0.01);
            for b in &p.rects[..i] {
                let apart = a[0] + a[2] <= b[0]
                    || b[0] + b[2] <= a[0]
                    || a[1] + a[3] <= b[1]
                    || b[1] + b[3] <= a[1];
                assert!(apart, "{a:?} {b:?}");
            }
        }
    }
    assert_eq!(place(&[], 500.0, 500.0), Placed::default());
}

/// 系の種類に合う組: 参照光の光束があれば干渉計（干渉のカードに光束の名前）、アフォーカルならアフォーカル、ほかは結像。
/// どれも「最初の組のまま」と見なし、設定か大きさを変えたら見なさない
#[test]
fn the_set_fits_the_kind_of_system() {
    let project = |v: Value| -> Project {
        let mut p = json!({
            "wavelengths": [{"um": 0.55}], "blocks": [],
            "aperture": {"type": "epd", "value": 1.0}, "fields": {"type": "angle", "points": []},
        });
        p.as_object_mut()
            .unwrap()
            .extend(v.as_object().unwrap().clone());
        serde_json::from_value(p).unwrap()
    };
    let of = |v: Value| fitting_set(&project(v));
    let plain = of(json!({}));
    assert_eq!(plain.name, "Imaging");
    assert_eq!(of(json!({"afocal": true})).name, "Afocal");
    let arms = of(json!({"beams": [
        {"name": "S", "path": "T", "role": "sample"},
        {"name": "R", "path": "R", "role": "reference"},
    ]}));
    assert_eq!(arms.name, "Interferometer");
    assert_eq!(arms.cards[0].analysis.params["beam1"], "S");
    assert_eq!(arms.cards[0].analysis.params["beam2"], "R");
    // 腕の傾きが縞に出る、検出面の上で重ねる
    assert_eq!(arms.cards[0].analysis.params["mode"], "detector");
    assert!(is_builtin(&plain.cards) && is_builtin(&arms.cards));
    let mut mine = plain.cards.clone();
    mine[0].size = CardSize::Large;
    assert!(!is_builtin(&mine));
    assert!(!is_builtin(&plain.cards[..2]));
    assert!(!is_builtin(&[]));
}

#[test]
fn saving_a_set_replaces_the_same_name() {
    let mut sets = Vec::new();
    let b = board();
    b.to_set("a").save_in(&mut sets).unwrap();
    b.to_set("b").save_in(&mut sets).unwrap();
    let one = Board {
        cards: vec![Card::new("psf")],
        ..Default::default()
    };
    one.to_set("a").save_in(&mut sets).unwrap();
    assert_eq!(sets.len(), 2);
    assert_eq!(sets[0].cards, one.cards);
    assert!(one.to_set(" ").save_in(&mut sets).is_err());
    assert!(Board::default().to_set("c").save_in(&mut sets).is_err());
}

/// 場ごとのカードは `spaces` に書いて読み戻せる。組むの場は `cards` で、知らない場は誤り
#[test]
fn each_space_has_its_cards() {
    let v = json!({
        "cards": [{"analysis": {"name": "spot"}}],
        "spaces": {"design": [{"analysis": {"name": "rms"}}], "tolerance": []},
    });
    let b = Board::from_value(&v).unwrap();
    assert_eq!(b.cards.len(), 1);
    assert_eq!(b.spaces[&Space::Design][0].analysis.name, "rms");
    assert!(b.spaces[&Space::Tolerance].is_empty());
    assert_eq!(Board::from_value(&b.to_value()).unwrap(), b);
    for (bad, what) in [
        (
            json!({"build": []}),
            "board spaces has an unknown key build",
        ),
        (json!({"design": [{"analysis": 1}]}), "board design card 1"),
    ] {
        let e = Board::from_value(&json!({"spaces": bad})).unwrap_err();
        assert!(e.contains(what), "{e}");
    }
    for s in Space::ALL {
        let p: Project = serde_json::from_value(json!({
            "wavelengths": [{"um": 0.55}], "blocks": [],
            "aperture": {"type": "epd", "value": 1.0}, "fields": {"type": "angle", "points": []},
        }))
        .unwrap();
        assert!(s.is_first(&s.first_cards(&p)), "{s:?}");
        assert!(!s.is_first(&[Card::new("rms")]));
        // 光源の無い系の測定の場に、計算できないカードを出さない
        if s == Space::Measure {
            assert!(s.first_cards(&p).is_empty());
            let mut fringes = Card::new("interference");
            fringes
                .analysis
                .params
                .insert("mode".into(), "detector".into());
            assert!(s.is_first(&[fringes, Card::new("power-budget")]));
        }
        assert_eq!(serde_json::to_value(s).unwrap(), s.key());
    }
}
