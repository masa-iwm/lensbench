//! 型の要求（[`Request`]）を処理する。型を付けていない method は JSON の口（[`super::answer`]）へ

use super::*;
use lensbench_project::edit_spec::Ref;

/// 要求を 1 つ処理する（鍵・中断・panic は呼び手の [`super::dispatch_req`]）
pub(super) fn run(
    sess: &Session,
    req: Request,
    bins: Vec<Bin>,
) -> Result<(Answer, Vec<Bin>), RpcErr> {
    // 系を変える要求の返事には、変えた後に当てている位置も
    let with_at = matches!(
        req.method(),
        "load" | "reload" | "system" | "undo" | "redo" | "set" | "edit" | "doc_set" | "doc_edit"
    );
    let mut v = match req {
        // 場の文書
        Request::Json { method, params } => match method.as_str() {
            "doc_get" => doc::doc_get(sess)?,
            "doc_set" => doc::doc_set(sess, &params)?,
            "doc_edit" => doc::doc_edit(sess, &params)?,
            "waves_from_source" => {
                with_file_source(sess, |fs| from_source::waves_from_source(fs, &params))??
            }
            "aperture_from_source" => {
                with_file_source(sess, |fs| from_source::aperture_from_source(fs, &params))??
            }
            "fit_camera" => with_file_source(sess, |fs| from_source::fit_camera(fs, &params))??,
            "fit_check" => from_source::fit_check(sess, &params)?,
            "change_type" => with_file_source(sess, |fs| change_type(fs, &params))??,
            "notices" => notices::notices(sess, &params)?,
            "zoom_from_states" => zoom_start::zoom_from_states(sess, &params)?,
            "motion_from_states" => zoom_start::motion_from_states(sess, &params)?,
            "focus_curve" => zoom_start::focus_curve(sess, &params)?,
            _ => return answer(&method, &params, bins),
        },
        // 減衰最小二乗の最適化（GUI の最適化パネル）
        Request::Optimize(op) => {
            return Ok((Answer::Optimize(Box::new(optimize(sess, *op)?)), Vec::new()))
        }
        // カタログレンズの差し替え探索（GUI）
        Request::Swap(r) => return Ok((Answer::Swap(Box::new(swap(sess, &r)?)), Vec::new())),
        // モンテカルロ公差
        Request::Tolerance(r) => {
            return Ok((
                Answer::Tolerance(Box::new(tolerance(sess, &r)?)),
                Vec::new(),
            ))
        }
        // ズーム軌跡（GUI のズームのパネル）
        Request::Zoom(z) => return Ok((Answer::Zoom(Box::new(zoom(sess, &z)?)), Vec::new())),
        // 熱の構成の表（読み込んだ系は変えない。.zmx に書くのは write の thermal）
        Request::Thermal(t) => {
            let (s, _) = sess.current()?;
            return Ok((
                Answer::Thermal(Box::new(thermal::view(&s, &t)?)),
                Vec::new(),
            ));
        }
        Request::Load(r) => {
            let mut spec = r.spec(sess)?;
            let at = std::mem::take(&mut spec.at);
            let l = sess.read_cached(&spec, false)?;
            let at = if r.at.is_some() || r.history == LoadHistory::Clear {
                // 位置を当てられなければ、読み込まずに誤り
                let shown = position::place(position::of_read(&l, &spec), &at)?;
                Some((at, shown))
            } else {
                None
            };
            let mut v = summary(&l.sys, &spec, &l.notes, &l.blocks);
            // GUI の変更の段は GUI が付けた名前で
            let label = r.step.map(|s| json!({ "gui": s }));
            store_loaded(sess, l, spec, r.history, false, label, r.steps, at);
            add_history(sess, &mut v);
            v
        }
        // 同じ読み方でファイルを読み直す（set で変えた値は捨てる）。別アプリが系のファイルを書き換えた後に使う
        Request::Reload { history: h } => {
            let (_, spec) = sess.current()?;
            let l = if sess.is_given(&spec) {
                sess.read_given(&spec, true)?
            } else {
                sess.read_cached(&spec, true)?
            };
            let mut v = summary(&l.sys, &spec, &l.notes, &l.blocks);
            store_loaded(sess, l, spec, h, true, None, Vec::new(), None);
            add_history(sess, &mut v);
            v
        }
        // 動きと絞りの位置を当てる（文書・読み込んだ系は変えない）
        Request::MotionAt { at } => position::motion_at(sess, at)?,
        Request::System => {
            let g = sess.served();
            let x = g
                .as_ref()
                .ok_or_else(|| RpcErr::app("no system (load first)"))?;
            summary(&x.sys, &x.spec, &x.notes, &x.blocks)
        }
        // 読み込んだ後の set・edit（最適化の結果を当てたものも）を 1 段ずつ元に戻す・やり直す（100 段まで。
        // 同じパラメータの set が 1 秒以内に続けば 1 段。load・reload で空になる。history: "push" で読めば読む前の系も 1 段）
        Request::Undo { steps } => step_history_n(sess, true, steps.max(1))?,
        Request::Redo { steps } => step_history_n(sess, false, steps.max(1))?,
        Request::History => history(sess),
        Request::Get(g) => {
            let (s, _) = sess.current()?;
            match g {
                GetReq::One(one) => json!({ "value": s.get_param(s.param(&one)?)? }),
                GetReq::Many(list) => {
                    let out = list
                        .iter()
                        .map(|spec| Ok(s.get_param(s.param(spec)?)?))
                        .collect::<Result<Vec<_>, RpcErr>>()?;
                    json!({ "values": out })
                }
            }
        }
        Request::Set { values } => {
            let (s, spec) = sess.current()?;
            let changes = parse_changes(&s, &values)?;
            let mut n = s.with_params(&changes)?;
            // マルチコンフィグの表の行の値なら、表の今の構成の列も
            n.sync_active_config();
            let names: Vec<String> = changes.iter().map(|(q, _)| n.param_name(*q)).collect();
            let rec = changes
                .iter()
                .zip(&names)
                .map(|((q, v), name)| Ok((name.clone(), s.get_param(*q)?, *v)))
                .collect::<Result<Vec<_>, lensbench_core::Error>>()?;
            store_changed(sess, n, spec, Change::Set(rec));
            let mut v = history(sess);
            v["changed"] = json!(names);
            v
        }
        // 系を .zmx に書き出す（別アプリに渡す）。プロジェクトの状態は全部を構成にする
        Request::Write {
            path,
            thermal,
            current_state,
        } => write_zmx(sess, &path, thermal, current_state)?,
        // 系の編集: ops の操作の列を順に当てる（どれかが失敗すれば系は変えない）
        Request::Edit { mut ops } => {
            let (s, spec) = sess.current()?;
            sess.files.check_op_paths(&mut ops, &s)?;
            let mut n = (*s).clone();
            let notes = lensbench_project::edit_ops::apply(&mut n, &ops).map_err(RpcErr::app)?;
            let hash = lensbench_project::sysfile::system_hash(&n).map_err(RpcErr::app)?;
            let count = n.surfaces.len();
            store_changed(sess, n, spec, Change::Edit(ops));
            let mut v = history(sess);
            v["notes"] = json!(notes);
            v["surfaces"] = json!(count);
            v["system_hash"] = json!(hash);
            v
        }
        // 面のデータを全部の項目で（set_surface_data と同じ形）と、その面のソルブ・ピックアップ（GUI の面の設定）
        Request::SurfaceData { surface } => {
            let (s, _) = sess.current()?;
            let j = match surface {
                Ref::Name(t) => s.find_surface(&t)?,
                Ref::Index(j) => j,
            };
            lensbench_project::edit_ops::surface_data(&s, j).map_err(RpcErr::app)?
        }
        // 系の設定: 波長・視野・開口・エイミング・環境・GLRS・ROPD・膜ファイルなど（edit の set_system_data と同じ形）
        Request::SystemData => {
            let (s, _) = sess.current()?;
            let v = lensbench_project::edit_ops::system_data(&s).map_err(RpcErr::app)?;
            json!({ "data": v })
        }
        // マルチコンフィグの表: 構成の数 n・今の構成 active・行（パラメータの名前と構成ごとの値）。
        // .zmx なら、ファイルのマルチコンフィグの数 zmx_cfgs と読んだ構成 zmx_cfg も
        Request::ConfigTable => {
            return Ok((
                Answer::ConfigTable(Box::new(config_table(sess)?)),
                Vec::new(),
            ))
        }
        Request::Configs => configs(sess)?,
        // 面の操作をプロジェクトのブロックへ書き戻した結果（保存しない、GUI の組合せの面の表）
        Request::WriteBack { ops } => save_project::write_back(sess, ops)?,
        // 系ファイルに保存する（編集・set の後の系をそのまま）
        Request::Save { path } => {
            let (s, _) = sess.current()?;
            lensbench_project::sysfile::save(&system_path(sess, &path)?, &s)
                .map_err(RpcErr::app)?;
            let hash = lensbench_project::sysfile::system_hash(&s).map_err(RpcErr::app)?;
            let notes = lensbench_project::sysfile::save_notes(&s);
            json!({ "written": path, "system_hash": hash, "notes": notes })
        }
        // 今の系の面 from〜to だけを系ファイル（面の並び）に書き出す（GUI のレンズデータの「選んだ範囲を書き出す」）。
        // 物体面・像面は残し、範囲の外の面は消す（外を参照するピックアップ・ソルブは外れる）。絞りが範囲の外なら from を絞りに
        Request::SaveRange { path, from, to } => {
            let (s, _) = sess.current()?;
            let s = range_system(&s, from, to).map_err(|e| RpcErr::app(e.to_string()))?;
            lensbench_project::sysfile::save(&system_path(sess, &path)?, &s)
                .map_err(RpcErr::app)?;
            let notes = lensbench_project::sysfile::save_notes(&s);
            json!({ "written": path, "surfaces": s.surfaces.len(), "notes": notes })
        }
        Request::Surfaces => {
            return Ok((Answer::Surfaces(Box::new(surfaces_view(sess)?)), Vec::new()))
        }
        Request::Analyze(r) => return Ok((analyze(sess, &r)?, Vec::new())),
        Request::Layout(r) => return Ok((layout(sess, &r)?, Vec::new())),
        // レイアウトをファイルに書き出す（GUI の書き出し。形式は拡張子で、CLI の layout -o と同じ）
        Request::LayoutExport(r) => layout_export(sess, &r)?,
        // 系のレポート（HTML）を書き出す（GUI のメニュー。CLI の report と同じ中身）
        Request::Report(r) => report(sess, &r)?,
        // 要素の図面（ISO 10110）を書き出す（GUI のメニュー。CLI の drawing と同じ中身）
        Request::Drawing(r) => drawing(sess, &r)?,
        Request::Preview { load, layout } => {
            return Ok((preview_of(sess, &load, &layout)?, Vec::new()))
        }
        Request::Trace(r) => return trace(sess, &r, bins).map(|(v, b)| (Answer::Json(v), b)),
        Request::Plugin(r) => return plugin(sess, &r, bins).map(|(v, b)| (Answer::Json(v), b)),
        Request::Ping => json!({ "version": lensbench_core::VERSION }),
        Request::Describe => {
            let a: Vec<&str> = crate::analyses().iter().map(|d| d.meta().name).collect();
            let v = lensbench_core::VERSION;
            json!({ "version": v, "protocol": PROTOCOL, "methods": METHODS, "analyses": a })
        }
        Request::Shutdown => json!(true),
        // 1 つの面の値（番号は名前と同じく引く）
        Request::Surface { surface } => {
            let (s, _) = sess.current()?;
            let j = match surface {
                Ref::Name(t) => s.find_surface(&t)?,
                Ref::Index(j) => s.find_surface(&j.to_string())?,
            };
            let fields =
                lensbench_project::edit_ops::surf_fields_json(&s, j).map_err(RpcErr::app)?;
            json!({ "surface": j, "fields": fields })
        }
        // .zmx のマルチコンフィグを表にする edit の操作: 各構成を読み、構成で違うパラメータを行にする。
        // 表にできない違い（ガラス・無視・面の数・半径以外の値）は notes に
        Request::ConfigDiff => {
            let Current { spec, src, .. } = sess.current_full()?;
            config_diff(&spec, &src)?
        }
        // 系ファイルに保存する（編集・set の後の系をそのまま）
        Request::SaveProject { path } => save_project::save_project(sess, &path)?,
        Request::Plugins => crate::load::plugins_json(),
        // analyze の解析の設定の項目（名前・型・既定・説明。GUI の設定欄）
        Request::AnalysisArgs { cmd } => {
            let args = crate::params::analysis_args(&cmd).ok_or_else(|| {
                RpcErr::params(format!(
                    "{cmd} is not an analyze analysis (see plugins for the list)"
                ))
            })?;
            json!({ "cmd": cmd, "args": args })
        }
        // カタログを探す一覧（GUI のカタログブラウザ）
        Request::Glasses(r) => catalog::glasses(sess, &r)?,
        Request::Lenses(r) => catalog::lenses(sess, &r)?,
        Request::CatalogSearch(r) => catalog::catalog_search(sess, &r)?,
        // ユーザーカタログ: 読み込んだプロジェクトのブロック・範囲を項目に保存、一覧、名前・説明の変更と削除
        Request::CatalogAdd(r) => catalog::catalog_add(sess, &r)?,
        Request::CatalogItems { catalog } => catalog::catalog_items(sess, &catalog)?,
        Request::CatalogEdit(r) => catalog::catalog_edit(sess, &r)?,
        // カタログの未完の品に厚さ・径を足し、補足のカタログ（ユーザーカタログ）に普通の品として保存
        Request::CatalogFill(r) => catalog::catalog_fill(sess, &r)?,
        // 品の詳しい形の STEP を 1 件取ってキャッシュに置き、簡易外形と比べる（CLI の cad-step）
        Request::CadStep(r) => catalog::cad_step(sess, &r)?,
        // STEP のファイルを測る（CLI の catalog-step）
        Request::CatalogStep(r) => catalog::catalog_step(sess, &r)?,
    };
    if with_at && v.is_object() {
        position::add_at(sess, &mut v);
    }
    Ok((Answer::Json(v), Vec::new()))
}

/// システムを書き出すパス（書いてよい場所で、読み込んだプロジェクトの上でない）
fn system_path(sess: &Session, path: &std::path::Path) -> Result<std::path::PathBuf, RpcErr> {
    let to = sess.files.check_path(path, true)?;
    let Current { spec, .. } = sess.current_full()?;
    lensbench_project::open::keep_project(&spec.file, &to).map_err(RpcErr::app)?;
    Ok(to)
}

/// マルチコンフィグの表（`config_table`）
fn config_table(sess: &Session) -> Result<views::ConfigTable, RpcErr> {
    let Current {
        sys: s, spec, src, ..
    } = sess.current_full()?;
    let rows = lensbench_design::views::ConfigRow::of(&s);
    let (n, active) = s.configs().map_or((1, 1), |c| (c.n, c.active));
    // 読み込んだときのファイルの中身から（.zmx でなければ 1）
    let zmx_cfgs = src.configurations()?;
    Ok(views::ConfigTable {
        n,
        active,
        rows,
        zmx_cfgs,
        zmx_cfg: spec.cfg,
    })
}

/// 系を .zmx に書き出す。thermal なら今の構成から熱の構成を作って（読み込んだ系は変えない）。状態のあるプロジェクトは全部の
/// 状態を構成として書き、current_state なら今の状態だけ。書かなかった状態・光束は注意に
fn write_zmx(
    sess: &Session,
    path: &std::path::Path,
    thermal: Option<lensbench_core::thermal::ThermalSpec>,
    current_state: bool,
) -> Result<Value, RpcErr> {
    let cur = sess.shown_full()?;
    let to = system_path(sess, path)?;
    let mut notes: Vec<String> = Vec::new();
    if let Some(p) = cur.src.project() {
        notes.extend(p.design.zmx_notes().into_iter().map(String::from));
    }
    if let Some(t) = thermal {
        let th = thermal::make(&cur.sys, &t)?;
        notes.extend(th.warnings);
        notes.extend(zmx_write::save_titled(&to, &th.system, &th.names)?);
        return Ok(json!({ "written": path, "notes": notes }));
    }
    let set = match cur.src.project() {
        Some(p) if !current_state => crate::load::zmx_set(p, cur.spec.state.as_deref()),
        _ => Default::default(),
    };
    notes.extend(set.notes);
    if set.states.is_empty() {
        notes.extend(zmx_write::save(&to, &cur.sys)?);
        return Ok(json!({ "written": path, "notes": notes }));
    }
    let sel = crate::load::Overlay {
        state_list: set.states,
        ..Default::default()
    };
    let (systems, said) = super::layout::overlaid(&cur.spec, &sel, Some(&cur))?;
    notes.extend(said);
    let (names, systems): (Vec<String>, Vec<System>) = systems.into_iter().unzip();
    // 状態を選ばずに見ている系（状態を当てない値）が、どの状態とも違うとき
    if cur.spec.state.is_none() {
        let hash = |s: &System| lensbench_project::sysfile::system_hash(s).map_err(RpcErr::app);
        let now = hash(&cur.sys)?;
        let mut same = false;
        for s in &systems {
            same |= hash(s)? == now;
        }
        if !same {
            notes.push(
                "the base values shown now (no state) are not one of the states, so they were not written to the .zmx"
                    .into(),
            );
        }
    }
    notes.extend(zmx_write::save_configs(&to, &systems, &names)?);
    Ok(json!({ "written": path, "notes": notes, "configs": names }))
}

/// `change_type` {state, fields | aperture} か {changes: [それの並び]}: 視野か開口の種類を、全部の状態と動きの表で替える操作
/// （[`crate::retype`]）
fn change_type(fs: &crate::source::FileSource, p: &Value) -> Result<Value, RpcErr> {
    use crate::retype::{change_type, change_types, Retyped};
    let of = |r: &Retyped| json!({"from": r.from, "to": r.to, "left": r.left, "notes": r.notes});
    if let Some(l) = p.get("changes") {
        known_keys(p, &["changes"])?;
        let bad = || RpcErr::params("changes must be a list");
        let list = l.as_array().ok_or_else(bad)?;
        let list = list.iter().map(one_type).collect::<Result<Vec<_>, _>>()?;
        let done = change_types(&*fs.file()?, fs.c, &list)?;
        let ops: Vec<_> = done.iter().flatten().flat_map(|r| &r.ops).collect();
        let told = done.iter().map(|r| match r {
            Ok(r) => {
                let mut v = of(r);
                v["was"] = json!(r.was.map(|k| k.key()));
                v
            }
            Err(e) => json!({ "error": e.to_string() }),
        });
        return Ok(json!({ "ops": ops, "changes": told.collect::<Vec<_>>() }));
    }
    let (state, to) = one_type(p)?;
    let r = change_type(&*fs.file()?, fs.c, state.as_deref(), to)?;
    let mut v = of(&r);
    v["ops"] = json!(r.ops);
    Ok(v)
}

/// {state, fields | aperture} を、状態と種類に
fn one_type(p: &Value) -> Result<(Option<String>, crate::retype::To), RpcErr> {
    use crate::retype::To;
    known_keys(p, &["state", "fields", "aperture"])?;
    let read = |e: serde_json::Error| RpcErr::params(e.to_string());
    let given = |k: &str| p.get(k).filter(|v| !v.is_null()).cloned();
    let state: Option<String> = match given("state") {
        Some(v) => Some(serde_json::from_value(v).map_err(read)?),
        None => None,
    };
    let to = match (given("fields"), given("aperture")) {
        (Some(v), None) => To::Fields(serde_json::from_value(v).map_err(read)?),
        (None, Some(v)) => To::Aperture(serde_json::from_value(v).map_err(read)?),
        _ => return Err(RpcErr::params("give fields or aperture (one of them)")),
    };
    Ok((state, to))
}
