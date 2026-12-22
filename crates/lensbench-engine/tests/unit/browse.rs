//! `lensbench_engine::browse` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::vfs;
use serde_json::{json, Value};
use std::path::PathBuf;

use lensbench_engine::browse::*;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn glass_list_has_nd_vd() {
    let v = glasses(&[root().join("tests/glass")]);
    let g = v["glasses"].as_array().unwrap();
    let bk7 = g.iter().find(|x| x["name"] == "N-BK7").expect("N-BK7");
    assert_eq!(bk7["catalog"], "SCHOTT");
    assert!((bk7["nd"].as_f64().unwrap() - 1.5168).abs() < 1e-4);
    assert!((bk7["vd"].as_f64().unwrap() - 64.17).abs() < 0.05);
    // 同じフォルダを 2 回与えても重ねない
    let w = glasses(&[root().join("tests/glass"), root().join("tests/glass")]);
    assert_eq!(w["glasses"].as_array().unwrap().len(), g.len());
}

#[test]
fn lens_list_has_efl() {
    let v = lenses(
        &[root().join("examples/lenses/LB")],
        &[root().join("tests/glass")],
    )
    .unwrap();
    let l = v["lenses"].as_array().unwrap();
    assert_eq!(l.len(), 5);
    let p = l.iter().find(|x| x["part"] == "PCX-100").unwrap();
    assert_eq!(p["vendor"], "LB");
    assert!(p.get("error").is_none(), "{p}");
    assert!(p["efl"].as_f64().unwrap() > 0.0);
    assert!(p["diameter"].as_f64().unwrap() > 0.0);
    let a = l.iter().find(|x| x["part"] == "ACH-45").unwrap();
    assert_eq!(a["glasses"], json!(["N-SK16", "F2"]));
    // 貼り合わせは 2 枚、単レンズは 1 枚
    assert_eq!(a["pieces"], 2);
    assert_eq!(p["pieces"], 1);
}

/// 覚えた一覧: 2 回目は覚えたものを返し、フォルダの中のファイルが変わったら読み直す
#[test]
fn lens_list_cache_follows_files() {
    let tmp = std::env::temp_dir().join(format!("lensbench-lcache-{}", std::process::id()));
    let d = tmp.join("LB");
    let cache = tmp.join("cache");
    vfs::create_dir_all(&d).unwrap();
    for f in ["PCX-100.zmx", "ACH-45.zmx"] {
        std::fs::copy(root().join("examples/lenses/LB").join(f), d.join(f)).unwrap();
    }
    let g = [root().join("tests/glass")];
    let a = lenses_cached(std::slice::from_ref(&d), &g, &cache).unwrap();
    assert_eq!(a["lenses"].as_array().unwrap().len(), 2);
    assert!(vfs::is_file(cache.join(CACHE_FILE)));
    // 覚えたものを返す（目印を書き込んで確かめる）
    let mut c: Value =
        serde_json::from_str(&vfs::read_to_string(cache.join(CACHE_FILE)).unwrap()).unwrap();
    c["lenses"][0]["part"] = json!("CACHED");
    vfs::write(cache.join(CACHE_FILE), c.to_string()).unwrap();
    let b = lenses_cached(std::slice::from_ref(&d), &g, &cache).unwrap();
    assert_eq!(b["lenses"][0]["part"], "CACHED");
    // 別のフォルダの並びでは使わない
    let e = lenses_cached(&[d.clone(), d.clone()], &g, &cache).unwrap();
    assert_ne!(e["lenses"][0]["part"], "CACHED");
    // ファイルを足すと読み直す
    std::fs::copy(
        root().join("examples/lenses/LB/PCX-100.zmx"),
        d.join("PCX-101.zmx"),
    )
    .unwrap();
    let f = lenses_cached(std::slice::from_ref(&d), &g, &cache).unwrap();
    std::fs::remove_dir_all(&tmp).ok();
    assert_eq!(f["lenses"].as_array().unwrap().len(), 3);
    assert!(f["lenses"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["part"] != "CACHED"));
}

/// 覚えた一覧: ユーザーカタログの品が見ているフォルダの外の .zmx を参照していても、その .zmx が変われば
/// 読み直す。変わらなければ覚えたものを返す
#[test]
fn lens_list_cache_follows_files_outside_the_folders() {
    let tmp = std::env::temp_dir().join(format!("lensbench-lcache-out-{}", std::process::id()));
    let (d, out, cache) = (tmp.join("LB2"), tmp.join("outside"), tmp.join("cache"));
    vfs::create_dir_all(&d).unwrap();
    vfs::create_dir_all(&out).unwrap();
    let lb = root().join("examples/lenses/LB");
    std::fs::copy(lb.join("PCX-100.zmx"), out.join("lens.zmx")).unwrap();
    // 品は並列に要約する数だけ置く（外の .zmx を読むのは作業のスレッド。その記録も deps に入る）
    let item = json!({
        "glass_catalogs": ["SCHOTT"],
        "blocks": [{"type": "import", "id": "Z", "source": {"file": {"path": "../outside/lens.zmx"}}}]});
    let items: serde_json::Map<String, Value> =
        (1..=8).map(|i| (format!("Z{i}"), item.clone())).collect();
    vfs::write(
        d.join("mine.json"),
        json!({"version": 1, "vendor": "ME", "items": items}).to_string(),
    )
    .unwrap();
    let g = [root().join("tests/glass")];
    let efl = |v: &Value| v["lenses"][0]["efl"].as_f64().unwrap();
    let a = lenses_cached(std::slice::from_ref(&d), &g, &cache).unwrap();
    assert!(a["lenses"][0].get("error").is_none(), "{a}");
    let e0 = efl(&a);
    // 参照先が変わらなければ覚えたものを返す（目印で確かめる）
    let mut c: Value =
        serde_json::from_str(&vfs::read_to_string(cache.join(CACHE_FILE)).unwrap()).unwrap();
    assert!(c["deps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x[0].as_str().unwrap().ends_with("lens.zmx")));
    c["lenses"][0]["part"] = json!("CACHED");
    vfs::write(cache.join(CACHE_FILE), c.to_string()).unwrap();
    let b = lenses_cached(std::slice::from_ref(&d), &g, &cache).unwrap();
    assert_eq!(b["lenses"][0]["part"], "CACHED");
    // フォルダの外の .zmx を別の玉に替えると読み直す
    std::fs::copy(lb.join("ACH-45.zmx"), out.join("lens.zmx")).unwrap();
    let f = lenses_cached(std::slice::from_ref(&d), &g, &cache).unwrap();
    std::fs::remove_dir_all(&tmp).ok();
    assert_eq!(f["lenses"][0]["part"], "Z1");
    assert!((efl(&f) - e0).abs() > 1.0, "{e0} {f}");
}

/// 前もって作った一覧: 同じフォルダの並びのときだけ使う。読めなければいつもどおり読む
#[test]
fn prepared_lens_list() {
    let tmp = std::env::temp_dir().join(format!("lensbench-prep-{}", std::process::id()));
    vfs::create_dir_all(&tmp).unwrap();
    let lb = tmp.join("only-here-LB");
    vfs::create_dir_all(&lb).unwrap();
    std::fs::copy(
        root().join("examples/lenses/LB/PCX-100.zmx"),
        lb.join("PCX-100.zmx"),
    )
    .unwrap();
    let g = vec![root().join("tests/glass")];
    let idx = tmp.join("index.json");
    set_prepared(vec![lb.clone()], g.clone(), idx.clone());
    // 一覧のファイルがまだ無い: 読む
    assert_eq!(
        lenses(std::slice::from_ref(&lb), &g).unwrap()["lenses"][0]["part"],
        "PCX-100"
    );
    vfs::write(&idx, r#"{"lenses":[{"vendor":"X","part":"PREP"}]}"#).unwrap();
    assert_eq!(
        lenses(std::slice::from_ref(&lb), &g).unwrap()["lenses"][0]["part"],
        "PREP"
    );
    // ガラスの並びが違えば使わない
    let w = lenses(std::slice::from_ref(&lb), &[]).unwrap();
    std::fs::remove_dir_all(&tmp).ok();
    assert_eq!(w["lenses"][0]["part"], "PCX-100");
}

/// 前もって作った一覧の並びの後ろにフォルダを足しても、一覧を使い、結果は全部を読んだときと同じ
#[test]
fn prepared_lens_list_with_added_folders() {
    let tmp = std::env::temp_dir().join(format!("lensbench-prep-add-{}", std::process::id()));
    let head = tmp.join("head");
    let user = tmp.join("user");
    for d in [&head, &user] {
        vfs::create_dir_all(d).unwrap();
    }
    let lb = root().join("examples/lenses/LB");
    for p in ["PCX-100.zmx", "ACH-45.zmx"] {
        std::fs::copy(lb.join(p), head.join(p)).unwrap();
    }
    std::fs::copy(lb.join("BCX-50.zmx"), user.join("BCX-50.zmx")).unwrap();
    vfs::write(
        head.join("v.json"),
        r#"{"vendor": "ME", "url_template": "https://example.com/{part}", "items": {
            "F-1": {"kind": "filter", "url": "https://example.com/f1", "missing": ["thickness"], "specs": {"diameter": 25}},
            "F-2": {"kind": "filter", "url": "https://example.com/f2", "missing": ["thickness"], "specs": {"diameter": 25}}
        }, "overlay": {"NEW*": {"specs": {"coating": "head"}, "tags": ["head"]}}}"#,
    )
    .unwrap();
    // 足すカタログ: 頭の玉を参照する品、頭の未完の品を補った品、頭の玉への overlay（仕様・リンク）
    let me = |overlay: &str| {
        let lens = r#""blocks": [{"type": "lens", "source": {"catalog": {"vendor": "head", "part": "PCX-100"}}}]"#;
        vfs::write(
            user.join("me.json"),
            format!(
                r#"{{"vendor": "ME", "items": {{"NEW-1": {{"specs": {{"coating": "own"}}, {lens}}},
                    "NEW-2": {{{lens}}}, "F-1": {{"kind": "filter", {lens}}}}}}}"#
            ),
        )
        .unwrap();
        vfs::write(
            user.join("over.json"),
            format!(
                r#"{{"vendor": "head", "url_template": "https://example.com/h/{{part}}",
                    "items": {{}}, "overlay": {{"PCX*": {overlay}}}}}"#
            ),
        )
        .unwrap();
    };
    me(r#"{"specs": {"coating": "user"}, "tags": ["t"]}"#);
    let g = vec![root().join("tests/glass")];
    let h = vec![head.clone()];
    let idx = tmp.join("index.json");
    let split = lensbench_engine::split_rows(read_lenses(&h, &g).unwrap());
    vfs::write(&idx, split.to_string()).unwrap();
    set_prepared(h.clone(), g.clone(), idx.clone());
    let both = [head.clone(), user.clone()];
    // JSON の書き方（数の丸め）をそろえて比べる
    let norm = |v: Value| -> Value { serde_json::from_str(&v.to_string()).unwrap() };
    // 並びは、頭のフォルダの行の後に足したフォルダの行（全部を読むと、玉が先・ユーザーカタログの品が後）
    let sorted = |v: &Value| {
        let mut a = v["lenses"].as_array().unwrap().clone();
        a.sort_by_key(|r| (r["vendor"].to_string(), r["part"].to_string()));
        a
    };
    let full = norm(read_lenses(&both, &g).unwrap());
    let got = norm(lenses(&both, &g).unwrap());
    assert_eq!(sorted(&got), sorted(&full));
    assert_eq!(
        norm(lenses(&h, &g).unwrap()),
        norm(read_lenses(&h, &g).unwrap())
    );
    // 分けた形でも、分けていない一覧からでも同じ
    let rows = lens_rows(&both, &g).unwrap();
    assert_eq!(rows["catalogs"].as_array().unwrap().len(), 2, "{rows}");
    vfs::write(&idx, read_lenses(&h, &g).unwrap().to_string()).unwrap();
    assert_eq!(lens_rows(&both, &g).unwrap(), rows);
    assert_eq!(norm(lenses(&both, &g).unwrap()), got);
    let find = |v: &Value, p: &str| {
        let a = v["lenses"].as_array().unwrap();
        let x: Vec<Value> = a.iter().filter(|r| r["part"] == p).cloned().collect();
        assert_eq!(x.len(), 1, "{p}: {x:?}");
        x[0].clone()
    };
    assert_eq!(find(&got, "PCX-100")["specs"]["coating"], "user");
    assert_eq!(find(&got, "NEW-1")["specs"]["coating"], "own");
    assert_eq!(find(&got, "NEW-2")["specs"]["coating"], "head");
    assert_eq!(find(&got, "NEW-2")["url"], "https://example.com/NEW-2");
    assert!(find(&got, "F-1").get("incomplete").is_none());
    assert_eq!(find(&got, "F-2")["incomplete"], true);
    // 頭と同じメーカー（フォルダの名前）・型番の玉を足すと、足した玉で置き換わる。頭のカタログの品と同じ型番の
    // 玉では、品の行も残る
    let again = tmp.join("again/head");
    let me2 = tmp.join("again/ME");
    for d in [&again, &me2] {
        vfs::create_dir_all(d).unwrap();
    }
    std::fs::copy(lb.join("BCX-50.zmx"), again.join("PCX-100.zmx")).unwrap();
    std::fs::copy(lb.join("BCX-50.zmx"), me2.join("F-2.zmx")).unwrap();
    let dup = [head.clone(), again, me2];
    let want = norm(read_lenses(&dup, &g).unwrap());
    let have = norm(lenses(&dup, &g).unwrap());
    assert_eq!(sorted(&have), sorted(&want));
    assert_ne!(find(&have, "PCX-100")["efl"], find(&full, "PCX-100")["efl"]);
    // 一覧の方を使っている（頭のフォルダは読み直さない）
    let mut v = read_lenses(&h, &g).unwrap();
    v["lenses"][0]["part"] = json!("PREP");
    vfs::write(&idx, v.to_string()).unwrap();
    find(&lenses(&both, &g).unwrap(), "PREP");
    // 種類を決める overlay を足したときは、全部を読む
    me(r#"{"kind": "window"}"#);
    let got = norm(lenses(&both, &g).unwrap());
    assert_eq!(got, norm(read_lenses(&both, &g).unwrap()));
    assert_eq!(find(&got, "PCX-100")["category"], "window");
    std::fs::remove_dir_all(&tmp).ok();
}

/// 玉の無いカタログの鏡は、鏡の面の曲率半径・径を返す（エラーにしない）
#[test]
fn catalog_mirror_is_listed() {
    let dir = std::env::temp_dir().join(format!("lensbench-mirror-{}", std::process::id()));
    let d = dir.join("MIR");
    lensbench_core::vfs::create_dir_all(&d).unwrap();
    let src = lensbench_core::vfs::read_to_string(root().join("examples/lenses/LB/PCX-100.zmx"))
        .or_else(|_| {
            let b = lensbench_core::vfs::read(root().join("examples/lenses/LB/PCX-100.zmx"))?;
            let u: Vec<u16> = b[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            Ok::<_, std::io::Error>(String::from_utf16_lossy(&u))
        })
        .unwrap();
    // PCX-100 の 1 面目を凹面鏡（R = −200）にし、2 面目を消す
    let head = &src[..src.find("SURF 1").unwrap()];
    let text = format!(
        "{head}SURF 1\n  TYPE STANDARD\n  STOP\n  CURV -0.005\n  DISZ -100\n  GLAS MIRROR 0 0 1.5 40 0 0 0 0 0 0\n  DIAM 12.7 0 0 0 1 \"\"\nSURF 2\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n  DIAM 0 0 0 0 1 \"\"\n"
    );
    lensbench_core::vfs::write(d.join("CM-200.zmx"), text).unwrap();
    let v = lenses(std::slice::from_ref(&d), &[root().join("tests/glass")]).unwrap();
    let m = &v["lenses"][0];
    std::fs::remove_dir_all(&dir).ok();
    assert!(m.get("error").is_none(), "{m}");
    assert_eq!(m["mirror"], true);
    assert_eq!(m["pieces"], 0);
    assert!((m["radius"].as_f64().unwrap() + 200.0).abs() < 1e-9, "{m}");
    assert!((m["efl"].as_f64().unwrap() - 100.0).abs() < 1e-9, "{m}");
    assert!((m["diameter"].as_f64().unwrap() - 25.4).abs() < 1e-9, "{m}");
}
/// 軸外放物面鏡の品: 焦点距離は反射焦点距離 RFL、軸外の距離と軸外角も行に
#[test]
fn off_axis_parabola_row_has_its_reflected_focal_length() {
    let dir = std::env::temp_dir().join(format!("lensbench-browse-oap-{}", std::process::id()));
    let d = dir.join("LB");
    lensbench_core::vfs::create_dir_all(&d).unwrap();
    lensbench_core::vfs::write(
        d.join("oap.json"),
        r#"{"version": 1, "vendor": "LB", "items": {"OAP-30": {"kind": "mirror",
            "blocks": [{"type": "mirror", "off_axis": [0, 25.4], "surface": {"radius": -94.7941, "conic": -1, "semi": 12.7}}]}}}"#,
    )
    .unwrap();
    let v = lenses(std::slice::from_ref(&d), &[root().join("tests/glass")]).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let m = &v["lenses"][0];
    assert_eq!(m["off_axis"], json!([0.0, 25.4]), "{m}");
    // PFL 47.39705、OAD 25.4: RFL = PFL + OAD²/(4 PFL)、θ = 2 atan(OAD / (2 PFL))
    let (p, d) = (47.39705, 25.4);
    assert!(
        (m["efl"].as_f64().unwrap() - (p + d * d / (4.0 * p))).abs() < 1e-9,
        "{m}"
    );
    assert!(
        (m["off_axis_deg"].as_f64().unwrap() - 30.0).abs() < 0.01,
        "{m}"
    );
}

/// lensbench 形式のカタログ（ユーザーカタログの .json）: BS・鏡・プリズム・玉
#[test]
fn json_catalog_parts() {
    let v = lenses(
        &[root().join("examples/lenses/LBP")],
        &[root().join("tests/glass")],
    )
    .unwrap();
    let l = v["lenses"].as_array().unwrap();
    let get = |p: &str| {
        l.iter()
            .find(|x| x["part"] == p)
            .unwrap_or_else(|| panic!("{p}"))
    };
    let bs = get("BS-127");
    assert_eq!(bs["vendor"], "LB");
    assert_eq!(bs["kind"], "splitter");
    assert_eq!(bs["diameter"], 12.7);
    assert_eq!(bs["pieces"], 2);
    // 既定（cube）は書かない
    assert!(bs["splitter"].get("form").is_none(), "{bs}");
    assert!(bs["splitter"].get("arm").is_none());
    assert!(bs["source"]["catalog"]
        .as_str()
        .unwrap()
        .ends_with("parts.json"));
    assert_eq!(get("BSP-254")["pieces"], 1);
    let pm = get("PM-254");
    assert_eq!(pm["kind"], "mirror");
    assert_eq!(pm["radius"], 0.0);
    assert!(pm["efl"].is_null());
    assert_eq!(get("CM-254-100")["efl"], 100.0);
    let sl = get("SL-254-50");
    assert_eq!(sl["kind"], "lens");
    assert!(sl.get("error").is_none(), "{sl}");
    assert!((sl["efl"].as_f64().unwrap() - 50.0).abs() < 2.0, "{sl}");
    assert_eq!(sl["glasses"], json!(["N-BK7"]));
    // 種類・仕様・リンク
    assert_eq!(bs["category"], "splitter");
    assert_eq!(bs["url"], "https://example.com/lb/bs-127");
    assert_eq!(bs["specs"]["split_ratio"], "50:50");
    assert_eq!(bs["spec_source"], "架空の例");
    assert_eq!(bs["checked"], "2026-11-09");
    // url の無い品はカタログの url_template から
    assert_eq!(pm["url"], "https://example.com/lb/PM-254");
    assert_eq!(sl["category"], "lens");
    let w = get("WIN-254-3");
    assert_eq!(w["category"], "window");
    assert_eq!(w["kind"], "lens");
    assert!(w.get("error").is_none(), "{w}");
    // 面の並びだけの品（Jones 面の偏光子）
    let pol = get("POL-254");
    assert_eq!(pol["category"], "polarizer");
    assert_eq!(pol["kind"], "surfaces");
    assert_eq!(pol["jones"], true);
    assert_eq!(pol["diameter"], 25.4);
    assert!(pol.get("error").is_none(), "{pol}");
    // プリズムの品: 形の中身（使い方は出さない）、外形は入口の径と奥行き
    let cc = get("CC-254");
    assert_eq!(cc["kind"], "prism");
    assert_eq!(cc["category"], "prism");
    assert!(cc.get("error").is_none(), "{cc}");
    assert_eq!(cc["prism"]["kind"], "corner_cube");
    assert_eq!(cc["diameter"], 25.4);
    assert_eq!(cc["thickness"], 19.1);
    assert_eq!(cc["glasses"], json!(["N-BK7"]));
    assert_eq!(cc["pieces"], 1);
    assert!(cc["prism"].get("order").is_none());
    let hrr = get("HRR-254");
    assert_eq!(hrr["pieces"], 0);
    assert!((hrr["thickness"].as_f64().unwrap() - 25.4 / 2f64.sqrt()).abs() < 1e-12);
    // 直角プリズムは既定の種類なので書かない
    assert!(get("RAP-10")["prism"].get("kind").is_none());
    assert_eq!(get("RM-25")["prism"]["kind"], "roof");
    assert_eq!(get("KEM-10")["prism"]["kind"], "knife_edge");
    // 系のファイルなど、ユーザーカタログでない .json は出さない
    let w = lenses(
        &[root().join("examples/projects")],
        &[root().join("tests/glass")],
    )
    .unwrap();
    assert!(w["lenses"].as_array().unwrap().is_empty());
}

/// 同じメーカーの .json の overlay・url_template を .zmx の玉にも当て、絞り込む
#[test]
fn overlay_and_search() {
    use lensbench_catalog::spec::{CatalogQuery, ItemKind, SpecFilter};
    let paths = [
        root().join("examples/lenses/LB"),
        root().join("examples/lenses/LBP"),
    ];
    let glass = [root().join("tests/glass")];
    let v = lenses(&paths, &glass).unwrap();
    let l = v["lenses"].as_array().unwrap();
    let a = l.iter().find(|x| x["part"] == "ACH-45").unwrap();
    assert_eq!(a["category"], "lens");
    assert_eq!(a["url"], "https://example.com/lb/ACH-45");
    assert_eq!(a["specs"]["coating"], "AR 400-700 nm");
    assert_eq!(a["specs"]["wavelength_nm"], json!([400, 700]));
    assert_eq!(a["tags"], json!(["achromat"]));
    let b = l.iter().find(|x| x["part"] == "BCX-50").unwrap();
    assert!(b.get("specs").is_none());
    let parts = |q: CatalogQuery| -> Vec<String> {
        let v = search(&paths, &glass, &q).unwrap();
        v["lenses"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["part"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(
        parts(CatalogQuery {
            kinds: vec![ItemKind::Polarizer, ItemKind::Waveplate],
            ..Default::default()
        }),
        ["POL-254", "QWP-254-633"]
    );
    assert_eq!(
        parts(CatalogQuery {
            specs: vec![SpecFilter::parse("extinction_ratio>=1000").unwrap()],
            ..Default::default()
        }),
        ["PBS-127", "POL-254"]
    );
    // 一覧の値（efl）でも比べる
    assert_eq!(
        parts(CatalogQuery {
            kinds: vec![ItemKind::Lens],
            specs: vec![SpecFilter::parse("efl=40..60").unwrap()],
            ..Default::default()
        }),
        ["ACH-45", "BCX-50", "SL-254-50"]
    );
    assert_eq!(
        parts(CatalogQuery {
            text: "achromat".into(),
            ..Default::default()
        }),
        ["ACH-45"]
    );
    // 径 25.4 の素子が入る機構部品（保持径 25.4）、径 25 は入らない（保持径が 0.4 太い）
    assert_eq!(
        parts(CatalogQuery {
            fits: Some(25.4),
            ..Default::default()
        }),
        ["CP-30", "TUBE-25-30"]
    );
    assert!(parts(CatalogQuery {
        fits: Some(25.0),
        ..Default::default()
    })
    .is_empty());
}

/// 膜付きの鏡・BS の膜の名前
#[test]
fn json_catalog_coat() {
    let dir = std::env::temp_dir().join(format!("lensbench-coat-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    lensbench_core::vfs::write(
        dir.join("c.json"),
        r#"{"items": {
            "M": {"blocks": [{"type": "mirror", "surface": { "semi": 5, "coating": "HR" } }]},
            "B": {"blocks": [{"type": "splitter", "id": "BS", "size": 10, "glass": "N-BK7", "coat": "BS3", "ar": "AR2"}]}
        }}"#,
    )
    .unwrap();
    let v = lenses(std::slice::from_ref(&dir), &[]).unwrap();
    let l = v["lenses"].as_array().unwrap();
    let m = l.iter().find(|x| x["part"] == "M").unwrap();
    assert_eq!(m["coat"], "HR");
    let b = l.iter().find(|x| x["part"] == "B").unwrap();
    assert_eq!(b["coat"], "BS3");
    assert_eq!(b["splitter"]["ar"], "AR2");
    // メーカーはフォルダの名前
    assert_eq!(
        b["vendor"],
        dir.file_name().unwrap().to_string_lossy().as_ref()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// 面の並びのブロック 1 つの品: 空気中の面だけなら面の要約、ガラスのある面ならエラーの行
#[test]
fn json_catalog_surfaces_glass_is_error() {
    let dir = std::env::temp_dir().join(format!("lensbench-surfs-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    lensbench_core::vfs::write(
        dir.join("s.json"),
        r#"{"items": {
            "G": {"blocks": [{"type": "surfaces", "surfaces": [{ "radius": 51.5, "t": 4, "medium": "N-BK7", "semi": 12.7 }, {"semi": 12.7}]}]},
            "A": {"blocks": [{"type": "surfaces", "surfaces": [{"t": 1, "semi": 5}, {"semi": 5}]}]}
        }}"#,
    )
    .unwrap();
    let v = lenses(std::slice::from_ref(&dir), &[root().join("tests/glass")]).unwrap();
    let l = v["lenses"].as_array().unwrap();
    let g = l.iter().find(|x| x["part"] == "G").unwrap();
    assert!(g["error"].is_string(), "{g}");
    let a = l.iter().find(|x| x["part"] == "A").unwrap();
    assert_eq!(a["kind"], "surfaces");
    assert!(a.get("error").is_none(), "{a}");
    std::fs::remove_dir_all(&dir).ok();
}

/// レンズカタログの玉を参照する品（source: {vendor, part}）は、一覧のレンズカタログから玉を引いて要約する
#[test]
fn json_item_refers_to_catalog_lens() {
    let dir = std::env::temp_dir().join(format!("lensbench-catref-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    lensbench_core::vfs::write(
        dir.join("r.json"),
        r#"{"vendor": "LB", "items": {
            "PCX-100-AR": {"description": "PCX-100 に AR", "blocks": [{"type": "lens", "source": {"catalog": {"vendor": "LB", "part": "PCX-100"}}}]}
        }}"#,
    )
    .unwrap();
    let g = [root().join("tests/glass")];
    let v = read_lenses(&[root().join("examples/lenses/LB"), dir.clone()], &g).unwrap();
    let l = v["lenses"].as_array().unwrap();
    let base = l.iter().find(|x| x["part"] == "PCX-100").unwrap();
    let r = l.iter().find(|x| x["part"] == "PCX-100-AR").unwrap();
    assert!(r.get("error").is_none(), "{r}");
    for k in ["diameter", "thickness"] {
        assert_eq!(r[k], base[k], "{k}: {r} {base}");
    }
    let (a, b) = (r["efl"].as_f64().unwrap(), base["efl"].as_f64().unwrap());
    assert!((a - b).abs() < 1e-6 * b.abs(), "efl {a} {b}");
    // レンズカタログのフォルダが無ければ誤り（引けない）
    let v = read_lenses(std::slice::from_ref(&dir), &g).unwrap();
    let r = &v["lenses"].as_array().unwrap()[0];
    assert!(r["error"].is_string(), "{r}");
    std::fs::remove_dir_all(&dir).ok();
}

/// 未完の品は配置できない行で並び、catalog_fill で補った品が補足のカタログにあれば、その品だけが並ぶ
#[test]
fn incomplete_item_and_fill() {
    let dir = std::env::temp_dir().join(format!("lensbench-incomplete-{}", std::process::id()));
    let src = dir.join("vendor");
    let fill = dir.join("fill");
    lensbench_core::vfs::create_dir_all(&src).unwrap();
    lensbench_core::vfs::write(
        src.join("V_incomplete.json"),
        r#"{"version": 1, "vendor": "VEND", "note": "x", "items": {
            "F-1": {"kind": "filter", "url": "https://example.com/p/f1", "title": "Filter 1",
                    "missing": ["thickness"], "specs": {"diameter": 25, "price": "US$1"}, "notes": ["厚さが無い"]},
            "M-1": {"kind": "mirror", "url": "https://example.com/p/m1",
                    "missing": ["thickness", "diameter"], "specs": {}}
        }}"#,
    )
    .unwrap();
    let g = [root().join("tests/glass")];
    let v = read_lenses(std::slice::from_ref(&src), &g).unwrap();
    let l = v["lenses"].as_array().unwrap();
    let f = l.iter().find(|x| x["part"] == "F-1").unwrap();
    assert_eq!(f["incomplete"], true, "{f}");
    assert_eq!(f["kind"], "incomplete");
    assert_eq!(f["missing"], json!(["thickness"]));
    assert_eq!(f["diameter"], json!(25.0));
    assert!(f["thickness"].is_null());
    assert!(f.get("error").is_none(), "{f}");
    assert_eq!(f["category"], "filter");
    // 補う（serve の catalog_fill）
    let out = fill.join("VEND.json");
    let r = lensbench_engine::Session::new()
        .call(
            "catalog_fill",
            &json!({
                "catalog": src.join("V_incomplete.json").display().to_string(),
                "item": "F-1", "out": out.display().to_string(),
                "thickness": 3.0, "from": "page",
            }),
            None,
        )
        .unwrap();
    assert_eq!(r["vendor"], "VEND");
    assert_eq!(r["specs"]["thickness"], json!(3.0));
    // 枠付きで仕様表の値も渡すと、食い違う寸法を notes に、有効径は仕様表の値に
    let r = lensbench_engine::Session::new()
        .call(
            "catalog_fill",
            &json!({
                "catalog": src.join("V_incomplete.json").display().to_string(),
                "item": "F-1", "out": out.display().to_string(),
                "thickness": 3.0, "from": "step",
                "frame": {"bores": [{"z0": 0, "z1": 3.5, "diameter": 21.2}], "length": 3.5,
                          "outer_diameter": 25, "holds": {"diameter": 23, "seat_z": 0.25}},
                "spec": {"thickness": 2.0, "mount_thickness": 3.5, "clear_aperture": 21.0},
            }),
            None,
        )
        .unwrap();
    let notes: Vec<&str> = r["notes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .filter(|n| n.contains("STEP") && n.contains("spec table"))
        .collect();
    assert_eq!(
        notes,
        ["glass thickness: STEP 3 mm, spec table 2 mm (difference 1 mm)"],
        "{r}"
    );
    assert_eq!(r["specs"]["clear_aperture"], json!(21.0));
    // 足りない値が無ければ誤り
    assert!(lensbench_engine::Session::new()
        .call(
            "catalog_fill",
            &json!({
                "catalog": src.join("V_incomplete.json").display().to_string(),
                "item": "M-1", "out": out.display().to_string(), "thickness": 3.0,
            }),
            None,
        )
        .is_err());
    let v = read_lenses(&[src.clone(), fill.clone()], &g).unwrap();
    let l = v["lenses"].as_array().unwrap();
    let fs: Vec<&Value> = l.iter().filter(|x| x["part"] == "F-1").collect();
    assert_eq!(fs.len(), 1, "{fs:?}");
    let f = fs[0];
    assert!(f.get("incomplete").is_none(), "{f}");
    assert!(f.get("error").is_none(), "{f}");
    assert_eq!(f["vendor"], "VEND");
    assert_eq!(f["thickness"], json!(3.0));
    assert_eq!(f["diameter"], json!(25.0));
    assert_eq!(f["url"], "https://example.com/p/f1");
    // まだ補っていない品は未完のまま
    let m = l.iter().find(|x| x["part"] == "M-1").unwrap();
    assert_eq!(m["incomplete"], true);
    std::fs::remove_dir_all(&dir).ok();
}

/// 行を分けても中身は落ちない（残りの欄と合わせると元の行に戻る）
#[test]
fn split_rows_keep_every_field() {
    let d = |n: &str| root().join("examples/lenses").join(n);
    let full = read_lenses(
        &[d("LB"), d("LBP"), d("LBD")],
        &[root().join("tests/glass")],
    )
    .unwrap();
    let v = lensbench_engine::split_rows(full.clone());
    let rows = v["lenses"].as_array().unwrap();
    assert_eq!(
        v["catalogs"].as_array().unwrap().len(),
        2,
        "{}",
        v["catalogs"]
    );
    for (r, l) in rows.iter().zip(full["lenses"].as_array().unwrap()) {
        let mut m = r.as_object().unwrap().clone();
        let rest: Value = serde_json::from_str(m["rest"].as_str().unwrap()).unwrap();
        for k in lensbench_engine::REST_KEYS {
            assert!(!m.contains_key(k), "{k}: {r}");
        }
        if let Some(i) = m.remove("catalog") {
            assert_eq!(
                v["catalogs"][i.as_u64().unwrap() as usize],
                l["source"]["catalog"]
            );
        }
        m.remove("rest");
        m.extend(rest.as_object().unwrap().clone());
        let l: Value = serde_json::from_str(&l.to_string()).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&json!(m).to_string()).unwrap(),
            l
        );
    }
}
