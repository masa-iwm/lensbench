//! レイアウト図（layout・layout_export・configs）

use super::*;
use crate::layout::{Draw, Movie, Pick, RaySel, View};
use serde::{Deserialize, Serialize};

/// `layout` の params（光線の選び方・見る面・重ねる構成）。`layout_export` は [`LayoutExportReq`]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LayoutReq {
    /// 見る面（yz・xz・3d）
    pub plane: View,
    /// 視野（None で全視野）
    pub fields: Option<Pick>,
    /// 波長（None で主波長）
    pub waves: Option<Pick>,
    /// 瞳の上の並べ方の名前（読めることは確かめてある）
    pub fan: Option<String>,
    pub rays: Option<usize>,
    pub first: Option<usize>,
    pub last: Option<usize>,
    /// 折り返しを展開して描く
    pub unfold: bool,
    /// 像面まで届く光線だけを描く（描かない数は答えの `hidden_rays`）
    #[serde(default)]
    pub whole_rays: bool,
    /// 光線の色分け（field・wave・cfg、小文字）
    pub color: Option<String>,
    /// 機構部品を取った STEP の詳しい形で描く
    pub mech_detail: bool,
    /// 重ねる構成（.zmx のマルチコンフィグ・プロジェクトの状態・BS の経路。カンマ区切りか "all"）
    pub cfgs: Option<String>,
    pub states: Option<String>,
    pub beam_paths: Option<String>,
    /// 重ねる光束（名前のカンマ区切りか "all"）
    pub beams: Option<String>,
    /// 選んだ構成に今の系が無ければ、今の系も（最初に）描く。この字は、今の系が状態でも経路でもないときの名前
    #[serde(default)]
    pub with_current: Option<String>,
    /// 構成 k をずらす量 [dx, dy, dz]（空ならずらさない）
    pub offset: Vec<f64>,
    /// 今の位置の代わりに当てる動きと絞りの位置（この図だけ。`motion_at` の `at` と同じ）
    #[serde(default)]
    pub at: Option<Vec<lensbench_project::motions::MotionPos>>,
    /// 途中の面での評価の像面を描く（解析の `image_at` と同じ）。置けなければ描かずに `notes` に書く
    #[serde(default)]
    pub image_at: Option<lensbench_core::system::ImageAt>,
}

/// `layout_export` の params: 書き出すファイル（形式は拡張子）と、`layout` と同じ欄と書き出しの細かさ
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LayoutExportReq {
    pub file: String,
    pub layout: LayoutReq,
    pub width: Option<usize>,
    pub segments: Option<usize>,
    pub rings: Option<usize>,
    pub tube: Option<f64>,
    /// 2D の注記（`notes`: "labels"・"dims" のカンマ区切りか "all"）
    #[serde(default)]
    pub notes: crate::layout::NoteSel,
    #[serde(default)]
    pub note_size: Option<f64>,
    #[serde(default)]
    pub note_digits: Option<usize>,
    /// SVG・PNG の地を透明にする（params の `background` は `white`・`transparent`）
    #[serde(default)]
    pub transparent: bool,
    /// 動きに沿った動画にする（file は gif か png の連番）
    #[serde(default)]
    pub movie: Option<Movie>,
}

impl LayoutReq {
    /// serve の params（誤りの文は前と同じ）
    pub(crate) fn parse(p: &Value) -> Result<LayoutReq, RpcErr> {
        let pick = |k: &str| -> Result<Option<Pick>, RpcErr> {
            let bad = || RpcErr::params(format!("{k} must be numbers from 1 or \"all\""));
            match p.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(x)) => x.parse().map(Some).map_err(|_| bad()),
                Some(x) => {
                    let a = x.as_array().cloned().unwrap_or_else(|| vec![x.clone()]);
                    a.iter()
                        .map(|v| v.as_u64().map(|i| i as usize).ok_or_else(bad))
                        .collect::<Result<_, _>>()
                        .map(|v| Some(Pick::List(v)))
                }
            }
        };
        let flag = |k: &str| match p.get(k) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(RpcErr::params(format!("{k} must be true or false"))),
        };
        let unfold = flag("unfold")?;
        let plane = match p.get("plane") {
            None | Some(Value::Null) => View::YZ,
            Some(Value::String(x)) => x.parse().map_err(RpcErr::params)?,
            Some(_) => return Err(RpcErr::params("plane must be \"yz\", \"xz\" or \"3d\"")),
        };
        let fan = match p.get("fan").and_then(Value::as_str) {
            Some(f) => {
                f.parse::<lensbench_export::scene::Fan>()
                    .map_err(RpcErr::params)?;
                Some(f.to_string())
            }
            None => None,
        };
        let color = match p.get("color") {
            None | Some(Value::Null) => None,
            Some(Value::String(c)) if c.is_empty() => None,
            Some(Value::String(c)) => {
                c.parse::<lensbench_export::d2::ColorBy>()
                    .map_err(RpcErr::params)?;
                Some(c.to_ascii_lowercase())
            }
            Some(_) => return Err(RpcErr::params("color must be field, wave or cfg")),
        };
        // 構成の選び方（文字列か並び。"all" は全部）。BS の経路は load の beam_path に合わせて beam_paths
        let one = |k: &'static str| -> Result<Option<String>, RpcErr> {
            match p.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(x)) => Ok(Some(x.clone())),
                Some(Value::Number(x)) => Ok(Some(x.to_string())),
                Some(Value::Array(a)) if !a.is_empty() => a
                    .iter()
                    .map(|x| match x {
                        Value::String(t) => Ok(t.clone()),
                        Value::Number(n) => Ok(n.to_string()),
                        _ => Err(RpcErr::params(format!(
                            "{k} must be a string or a list of numbers"
                        ))),
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(|v| Some(v.join(","))),
                _ => Err(RpcErr::params(format!(
                    "{k} must be a string or a list of numbers (\"all\" for all)"
                ))),
            }
        };
        let offset: Vec<f64> = match p.get("offset") {
            None | Some(Value::Null) => Vec::new(),
            Some(v) => {
                let a: Vec<f64> = v
                    .as_array()
                    .map(|a| a.iter().filter_map(Value::as_f64).collect())
                    .unwrap_or_default();
                crate::layout::offset(&a)?;
                a
            }
        };
        Ok(LayoutReq {
            plane,
            fields: pick("fields")?,
            waves: pick("waves")?,
            fan,
            rays: opt_usize(p, "rays")?,
            first: opt_usize(p, "first")?,
            last: opt_usize(p, "last")?,
            unfold,
            whole_rays: flag("whole_rays")?,
            color,
            mech_detail: p["mech_detail"] == true,
            cfgs: one("cfgs")?,
            states: one("states")?,
            beam_paths: one("beam_paths")?,
            beams: one("beams")?,
            with_current: one("with_current")?,
            offset,
            at: match &p["at"] {
                Value::Null => None,
                _ => Some(request::positions(p)?),
            },
            image_at: match &p["image_at"] {
                Value::Null => None,
                v => Some(
                    serde_json::from_value(v.clone())
                        .map_err(|e| RpcErr::params(format!("image_at: {e}")))?,
                ),
            },
        })
    }

    /// 描く系（`at` があれば、今の位置の代わりにそれを当てた系）
    fn system(&self, sess: &Session) -> Result<Current, RpcErr> {
        let Some(at) = &self.at else {
            return sess.shown_full();
        };
        let c = sess.current_full()?;
        Ok(position::place(c.clone(), at)?.map_or(c, |s| s.current()))
    }

    /// 光線の色分け
    fn color_by(&self) -> Result<Option<lensbench_export::d2::ColorBy>, RpcErr> {
        self.color
            .as_deref()
            .map(|c| c.parse().map_err(RpcErr::params))
            .transpose()
    }

    /// 重ねる構成
    fn overlay(&self) -> crate::load::Overlay {
        crate::load::Overlay {
            state_list: Vec::new(),
            cfgs: self.cfgs.clone(),
            states: self.states.clone(),
            paths: self.beam_paths.clone(),
            beams: self.beams.clone(),
        }
    }

    /// 描く光線の選び方
    fn ray_sel(&self) -> Result<RaySel, RpcErr> {
        Ok(RaySel {
            fields: self.fields.clone(),
            waves: self.waves.clone(),
            fan: match &self.fan {
                Some(f) => Some(f.parse().map_err(RpcErr::params)?),
                None => None,
            },
            rays: self.rays,
            first: self.first,
            last: self.last,
            unfold: self.unfold,
            whole_rays: self.whole_rays,
        })
    }

    fn scene_opts(&self, s: &System) -> Result<lensbench_export::scene::Options, RpcErr> {
        Ok(self.ray_sel()?.options(s, self.plane)?)
    }

    /// 機構部品の詳しい形の読み手（mech_detail のとき）
    fn details(&self) -> Option<lensbench_export::detail::Details> {
        self.mech_detail.then(lensbench_cad::detail::details)
    }
}

impl LayoutExportReq {
    pub(crate) fn parse(p: &Value) -> Result<LayoutExportReq, RpcErr> {
        let file = p["file"]
            .as_str()
            .ok_or_else(|| RpcErr::params("layout_export needs file"))?
            .to_string();
        Ok(LayoutExportReq {
            file,
            layout: LayoutReq::parse(p)?,
            width: opt_usize(p, "width")?,
            segments: opt_usize(p, "segments")?,
            rings: opt_usize(p, "rings")?,
            tube: opt_f64(p, "tube")?,
            notes: match p.get("notes") {
                None | Some(Value::Null) => Default::default(),
                Some(Value::String(t)) => t.parse().map_err(RpcErr::params)?,
                Some(_) => {
                    return Err(RpcErr::params(
                        "notes must be a string (labels, dims, all or none)",
                    ))
                }
            },
            note_size: opt_f64(p, "note_size")?,
            note_digits: opt_usize(p, "note_digits")?,
            transparent: match p.get("background") {
                None | Some(Value::Null) => false,
                Some(Value::String(t)) => {
                    let b: lensbench_export::d2::Background = t.parse().map_err(RpcErr::params)?;
                    b == lensbench_export::d2::Background::Transparent
                }
                Some(_) => return Err(RpcErr::params("background must be white or transparent")),
            },
            movie: match p.get("motion") {
                None | Some(Value::Null) => None,
                Some(Value::String(m)) => {
                    let (n, fps) = (opt_usize(p, "frames")?, opt_f64(p, "fps")?);
                    Some(Movie::new(m.clone(), n, fps).map_err(RpcErr::params)?)
                }
                Some(_) => return Err(RpcErr::params("motion must be the name of a motion")),
            },
        })
        .and_then(|r| {
            crate::layout::check_notes(r.note_size, r.note_digits).map_err(RpcErr::params)?;
            Ok(r)
        })
    }
}

/// 断面図（YZ）の図形と、玉・群・面の位置（GUI のレイアウト図）。座標は [z, y] mm（大域座標）
///
/// `cfgs`・`states`・`paths`（並びか "all"）を与えると、その構成（.zmx のマルチコンフィグ・プロジェクトの状態・BS の経路）を
/// 重ねる。構成 k は `offset` [dx, dy, dz] の k 倍ずらす。.zmx のマルチコンフィグは読み込んだ系の表から（読み込んだ後の変更
/// set・edit が入る）。プロジェクトの別の状態・経路は読んだときのファイルから展開し、読み込んだ後の変更を当てる
/// （構成で値の違うパラメータの set は当てずに `notes` に書く）。`surfaces`・`units` は読み込んだ系のもの
#[doc(hidden)]
pub fn layout(sess: &Session, r: &LayoutReq) -> Result<Answer, RpcErr> {
    let c = r.system(sess)?;
    let mut a = layout_with(&c.sys, &c.spec, r, Some(&c), c.detector.as_ref().as_ref())?;
    // ブロックごとの面の範囲（読んだときのもの。面を足す・消す edit の後は空。GUI の組合せの図）
    if let Some(b) = sess.served().as_ref().map(|x| x.blocks.clone()) {
        fields(&mut a)["blocks"] = json!(*b);
    }
    Ok(a)
}

/// [`layout`]。loaded は読み込んだ系（None は s をファイルから読んだばかりの系として、重ねる構成もファイルから）。
/// 3D は網と光線を型のまま（[`Layout3d`]）、断面図は JSON
pub(super) fn layout_with(
    s: &System,
    spec: &LoadSpec,
    r: &LayoutReq,
    loaded: Option<&Current>,
    det: Option<&Value>,
) -> Result<Answer, RpcErr> {
    let (sc, notes) = layout_scene(s, spec, r, loaded, det, loaded.map(|c| &*c.faces))?;
    let mut a = if r.plane == View::D3 {
        Answer::Layout3d(Box::new(Layout3d::build(s, &sc, r.mech_detail)))
    } else {
        Answer::Json(view_json(s, &sc, r))
    };
    let v = fields(&mut a);
    if !notes.is_empty() {
        v["notes"] = json!(notes);
    }
    // 光線の色分け（field・wave・cfg）。省略なら書かない（GUI は重ね描きなら構成ごと、ほかは視野ごと）
    if let Some(c) = &r.color {
        v["color"] = json!(c);
    }
    if r.whole_rays {
        v["hidden_rays"] = json!(sc.hidden_rays);
    }
    Ok(a)
}

/// レイアウトの答えの、網と光線のほかの欄（[`layout_with`] の答えは JSON か 3D の図）
pub(super) fn fields(a: &mut Answer) -> &mut Value {
    match a {
        Answer::Layout3d(t) => &mut t.rest,
        Answer::Json(v) => v,
        _ => unreachable!("layout answers are JSON or a 3D layout"),
    }
}

/// layout_export: 2D（svg・png・dxf）は plane の面（"3d" なら yz）、3D（gltf・glb・obj・stl・step）は 3D の場面
/// （unfold は無視）
#[doc(hidden)]
pub fn layout_export(sess: &Session, r: &LayoutExportReq) -> Result<Value, RpcErr> {
    let file = r.file.as_str();
    let path = sess.files.check_path(Path::new(file), true)?;
    if let Some(m) = &r.movie {
        return movie_export(sess, r, m, &path);
    }
    let f = lensbench_export::LayoutFormat::from_path(&path).ok_or_else(|| {
        RpcErr::params(format!(
            "{file}: the extension must be svg, png, dxf, gltf, glb, obj, stl, step or stp"
        ))
    })?;
    let mut q = r.layout.clone();
    if f.is_2d() {
        if q.plane == View::D3 {
            q.plane = View::YZ;
        }
    } else {
        q.plane = View::D3;
        q.unfold = false;
    }
    let c = r.layout.system(sess)?;
    let (s, spec) = (&c.sys, &c.spec);
    let (sc, mut notes) = layout_scene(s, spec, &q, Some(&c), c.detector.as_ref().as_ref(), None)?;
    let (o2, o3) = r.options(sess, f.is_2d())?;
    let w = lensbench_export::write_layout(&path, &sc, &o2, &o3).map_err(RpcErr::app)?;
    notes.extend(w.notes);
    let mut v = json!({
        "written": path.display().to_string(),
        "format": format!("{f:?}").to_lowercase(),
        "solids": sc.solids.len(),
        "mechanics": sc.mechs.len(),
        "rays": sc.rays.len(),
        "notes": notes,
    });
    if r.layout.whole_rays {
        v["hidden_rays"] = json!(sc.hidden_rays);
    }
    Ok(v)
}

impl LayoutExportReq {
    /// 書き出しの設定。色分けの既定は CLI の layout と同じ（重ね描きなら構成ごと、ほかは視野ごと）
    fn options(
        &self,
        sess: &Session,
        flat: bool,
    ) -> Result<
        (
            lensbench_export::d2::Options2D,
            lensbench_export::mesh::Options3D,
        ),
        RpcErr,
    > {
        let draw = Draw {
            plane: if flat {
                self.layout.plane.plane()
            } else {
                Plane::YZ
            },
            color: self.layout.color_by()?,
            width: self.width.map(|w| w.min(u32::MAX as usize) as u32),
            segments: self.segments,
            rings: self.rings,
            tube: self.tube,
            mech_detail: self.layout.details(),
            notes: self.notes,
            note_size: self.note_size,
            note_digits: self.note_digits,
            background: if self.transparent {
                lensbench_export::d2::Background::Transparent
            } else {
                lensbench_export::d2::Background::White
            },
        };
        let (mut o2, o3) = draw.options(self.layout.overlay().any())?;
        if flat && self.notes.labels {
            let placed = crate::session::with_source(sess, crate::defs::bom::placements)??;
            if let Some(n) = o2.notes.as_mut() {
                n.labels = crate::layout::note_labels(&placed);
            }
        }
        Ok((o2, o3))
    }
}

/// layout_export の動画: 位置を変えた断面図を、同じ範囲のコマにして書く
fn movie_export(
    sess: &Session,
    r: &LayoutExportReq,
    m: &Movie,
    path: &Path,
) -> Result<Value, RpcErr> {
    if r.layout.overlay().any() {
        return Err(RpcErr::params(crate::layout::MOVIE_OVERLAY));
    }
    let base = sess.current_full()?;
    let now = match &r.layout.at {
        Some(at) => at.clone(),
        None => (sess.served().as_ref()).map_or_else(Vec::new, |x| x.at.clone()),
    };
    let at = m.positions(base.src.project(), &now)?;
    let mut notes = Vec::new();
    let frames = (at.iter())
        .map(|(at, _)| {
            lensbench_core::par::check_cancel()?;
            let s = position::place(base.clone(), at)?;
            Ok(s.map_or_else(|| base.clone(), |s| s.current()))
        })
        .collect::<Result<Vec<Current>, RpcErr>>()?;
    let mut q = r.layout.clone();
    if q.plane == View::D3 {
        q.plane = View::YZ;
    }
    let far = frames
        .iter()
        .any(|c| lensbench_export::scene::auto_first(&c.sys) != 0);
    let scenes = (frames.iter().zip(at))
        .map(|(c, (_, text))| {
            lensbench_core::par::check_cancel()?;
            let mut o = q.scene_opts(&c.sys)?;
            o.far = far;
            let det = c.detector.as_ref().as_ref();
            let mut said = Vec::new();
            o.sensor = crate::layout::sensor(det, &c.spec.lens_catalog, &mut said);
            for n in said {
                if !notes.contains(&n) {
                    notes.push(n);
                }
            }
            Ok((lensbench_export::scene::build(&c.sys, &o)?, text))
        })
        .collect::<Result<Vec<_>, RpcErr>>()?;
    let (o2, _) = r.options(sess, true)?;
    let files = lensbench_export::movie::write(path, &scenes, &o2, m.fps).map_err(RpcErr::app)?;
    let files: Vec<String> = files.iter().map(|p| p.display().to_string()).collect();
    Ok(json!({
        "written": files.first(),
        "files": files,
        "format": path.extension().map(|x| x.to_string_lossy().to_lowercase()),
        "frames": scenes.len(),
        "notes": notes,
    }))
}

/// 選んだ構成の系と名前と、読み直した構成に変更を当てられなかった説明。ファイルから展開した構成には、読み込んだ
/// 後の変更（set・edit）を当てる
pub(super) fn overlaid(
    spec: &LoadSpec,
    sel: &crate::load::Overlay,
    loaded: Option<&Current>,
) -> Result<crate::load::Overlaid, RpcErr> {
    let (systems, notes) = overlaid_faces(spec, sel, loaded)?;
    Ok((systems.into_iter().map(|o| (o.0, o.1)).collect(), notes))
}

/// [`overlaid`] の系 1 つ: 名前・系・面ごとの名前（今の系と同じ面の並びなら空）・今の系そのものか
type NamedSystem = (String, System, crate::load::Faces, bool);

/// [`overlaid`] に、系の面ごとの名前も付けて返す
fn overlaid_faces(
    spec: &LoadSpec,
    sel: &crate::load::Overlay,
    loaded: Option<&Current>,
) -> Result<(Vec<NamedSystem>, Vec<String>), RpcErr> {
    let (systems, mut notes) =
        crate::load::overlay_in(spec, sel, loaded.map(|c| (&*c.src, &*c.moved)))?;
    let log = loaded.map_or(&[][..], |c| &c.log[..]);
    let from = loaded.map_or(&[][..], |c| &c.faces[..]);
    let systems = systems
        .into_iter()
        .map(|o| {
            let label = if o.name.is_empty() {
                "configuration".to_string()
            } else {
                o.name.clone()
            };
            // 今の状態・構成で、面の並びも今の系と同じ（既定の経路を名前で選んだときも）
            let now = loaded.is_some_and(|c| match &c.moved.configs {
                Some(_) => o.name == format!("C{}", active_cfg(&c.moved, spec)),
                None => {
                    let same = !o.faces.is_empty() && o.faces[..] == *from;
                    o.edited || (o.state == spec.state && same)
                }
            });
            let (sy, faces) = if o.edited {
                (o.sys, Vec::new())
            } else {
                let sy = replay(o.sys, log, (from, &o.faces), &label, &mut notes)?;
                (sy, o.faces)
            };
            let sy = match loaded {
                Some(c) => c.stop(sy, &label, &mut notes)?,
                None => sy,
            };
            Ok((o.name, sy, faces, now))
        })
        .collect::<lensbench_core::Result<Vec<_>>>()
        .map_err(RpcErr::app)?;
    Ok((systems, notes))
}

/// layout・layout_export の場面（構成を選べば重ねる）と、読み直した構成に変更を当てられなかった説明。立体・面の番号は
/// 各構成の系のもの。`now` を渡せば、その面の名前で今の系の番号にする
pub(super) fn layout_scene(
    s: &System,
    spec: &LoadSpec,
    r: &LayoutReq,
    loaded: Option<&Current>,
    det: Option<&Value>,
    now: Option<&crate::load::Faces>,
) -> Result<(lensbench_export::scene::Scene, Vec<String>), RpcErr> {
    let sel = r.overlay();
    if !sel.any() {
        // 像面の検出器のセンサの外形（読んだときの検出器のブロックから。重ね描きでは構成ごとの検出器を引けないので描かない）
        let mut notes = Vec::new();
        let mut opt = r.scene_opts(s)?;
        opt.sensor = crate::layout::sensor(det, &spec.lens_catalog, &mut notes);
        if let Some(at) = &r.image_at {
            match s.image_plane(at) {
                Ok(e) => opt.eval = Some(e),
                Err(e) => notes.push(format!("evaluation plane: {e}")),
            }
        }
        return Ok((lensbench_export::scene::build(s, &opt)?, notes));
    }
    let (mut systems, notes) = overlaid_faces(spec, &sel, loaded)?;
    if let Some(name) = (r.with_current.as_ref()).filter(|_| !systems.iter().any(|o| o.3)) {
        let own = match sel.paths.is_some() {
            true => spec.path.clone(),
            false => spec.state.clone(),
        };
        let name = own.unwrap_or_else(|| name.clone());
        systems.insert(0, (name, s.clone(), Vec::new(), true));
    }
    let (systems, faces): (Vec<_>, Vec<_>) =
        (systems.into_iter().map(|(n, s, f, _)| ((n, s), f))).unzip();
    let offset = if r.offset.is_empty() {
        [0.0; 3]
    } else {
        crate::layout::offset(&r.offset)?
    };
    use lensbench_export::scene;
    // 描き始める所をそろえる（物体面から描けない構成があれば全部面 1 の手前から。CLI の layout と同じ）
    let far = systems.iter().any(|x| scene::auto_first(&x.1) != 0);
    let to = crate::layout::placements(&systems, &sel, Some(s), spec.path.as_deref());
    let mut parts = Vec::with_capacity(systems.len());
    let now = now.map_or(&[][..], |f| &f[..]);
    for (((name, sy), to), faces) in systems.iter().zip(&to).zip(&faces) {
        // 視野・波長の数は構成ごとに違いうるので、選びも構成ごとに
        let mut opt = r.scene_opts(sy)?;
        opt.far = far;
        // 指した面の無い構成には描かない
        opt.eval = r.image_at.as_ref().and_then(|at| sy.image_plane(at).ok());
        let mut sc = scene::build(sy, &opt).map_err(|x| RpcErr::app(format!("{name}: {x}")))?;
        if let Some(f) = to {
            sc.place(f);
        }
        // 立体・面の番号は、今の系の同じ面の番号に（BS の別の経路は面の並びが違う）。今の系に無い面は番号なし。
        // 物体面・像面は名前が無いので、今の系の物体面・像面に
        if !faces.is_empty() && !now.is_empty() {
            sc.renumber(|j| {
                if j == 0 {
                    return Some(0);
                }
                if j == sy.image() {
                    return Some(s.image());
                }
                let f = faces.get(j)?.as_ref()?;
                now.iter().position(|x| x.as_ref() == Some(f))
            });
        }
        parts.push((name.clone(), sc));
    }
    Ok((scene::overlay(parts, offset)?, notes))
}

/// 重ねて描ける構成: .zmx は構成の数、プロジェクトは状態の名前と BS の経路（今の状態で）
#[doc(hidden)]
pub fn configs(sess: &Session) -> Result<Value, RpcErr> {
    let Current { sys, spec, src, .. } = sess.current_full()?;
    let kind = src.kind();
    if kind != lensbench_project::open::FileKind::Project {
        let n = if kind == lensbench_project::open::FileKind::SystemFile {
            1
        } else if let Some(t) = &sys.configs {
            // マルチコンフィグの表を読めていれば表の構成の数（読み込んだ後に set_config_count で変えたものも）
            t.n
        } else {
            // 読み込んだときのファイルの中身から（読み直さない）
            src.configurations()?
        };
        let cfg = active_cfg(&sys, &spec);
        return Ok(json!({ "cfgs": n, "cfg": cfg, "states": [], "beams": [], "paths": [] }));
    }
    let paths = src.paths(&spec.open_spec())?;
    Ok(json!({
        "cfgs": 1,
        "states": src.states(),
        "beams": src.beams(),
        "state": spec.state,
        "paths": paths,
        "path": spec.path,
    }))
}

/// 場面を断面図（yz・xz）の JSON に
fn view_json(s: &System, sc: &lensbench_export::scene::Scene, r: &LayoutReq) -> Value {
    let mut v = scene_json(s, sc, r.plane.plane());
    if r.unfold {
        // 面の頂点も展開した位置に（寸法線・群の位置）
        let maps = lensbench_export::scene::unfold_maps(s);
        let fr = s.frames();
        let xz = v["plane"] == "xz";
        if let Some(a) = v["surfaces"].as_array_mut() {
            for (j, x) in a.iter_mut().enumerate() {
                if let (Some(f), Some(m)) = (fr.surf[j], maps.get(j)) {
                    let q = m.0.point(f.o);
                    x["vertex"] = json!(if xz { [q[2], q[0]] } else { [q[2], q[1]] });
                    x["depth"] = json!(if xz { q[1] } else { q[0] });
                }
            }
        }
        v["unfold"] = json!(true);
    }
    v["points"] = json!(points_json(s, r));
    v
}

/// 光軸の上の点（[`lensbench_core::axis_points`]）。基点の波長は描く波長のうち主波長（無ければ先頭）。`at`・`value` は
/// 無限遠なら null
fn points_json(s: &System, r: &LayoutReq) -> Vec<Value> {
    let w = match &r.waves {
        Some(Pick::List(v) | Pick::Present(v)) if !v.contains(&(s.primary + 1)) => v
            .iter()
            .find(|&&k| (1..=s.wavelengths.len()).contains(&k))
            .map_or(s.primary, |k| k - 1),
        _ => s.primary,
    };
    let maps = if r.unfold {
        lensbench_export::scene::unfold_maps(s)
    } else {
        Vec::new()
    };
    let xz = r.plane.plane() == Plane::XZ;
    // 図の面の 2 つの成分と、図の面に垂直な成分
    let pr = |q: [f64; 3]| {
        if xz {
            [q[2], q[0], q[1]]
        } else {
            [q[2], q[1], q[0]]
        }
    };
    lensbench_core::axis_points::axis_points(s, w)
        .into_iter()
        .map(|p| {
            let map = maps.get(p.leg.0).map(|m| if p.leg.1 { m.1 } else { m.0 });
            let at = p.at.map(|q| map.map_or(q, |m| m.point(q)));
            let axis = map.map_or(p.axis, |m| lensbench_core::math::mv(&m.a, p.axis));
            json!({
                "kind": p.kind.name(), "image_side": p.image_side, "wave": p.wave + 1, "surface": p.from,
                "value": p.value, "semi": p.semi, "at": at.map(pr), "axis": pr(axis),
            })
        })
        .collect()
}

/// 図の答えの `units`: レンズ・群の名前と面の範囲、動き、名前が自動か（断面図と 3D で同じ）
pub(super) fn units_json(s: &System) -> Vec<Value> {
    s.units
        .iter()
        .enumerate()
        .map(|(i, u)| json!({ "name": u.name, "spans": u.spans, "motion": u.motion, "shift": s.unit_shift(i), "auto": u.auto }))
        .collect()
}

/// 図の立体・面の番号（重ねた別の構成だけにある面は null）
pub(super) fn face_no(j: usize) -> Option<usize> {
    (j != lensbench_export::scene::NO_SURF).then_some(j)
}

/// 場面を GUI の断面図の JSON に（座標は [z, y]、xz 面なら [z, x]）
fn scene_json(s: &System, sc: &lensbench_export::scene::Scene, plane: Plane) -> Value {
    use lensbench_export::scene;
    let n = 48;
    let xz = plane == Plane::XZ;
    let pr = |q: [f64; 3]| if xz { [q[2], q[0]] } else { [q[2], q[1]] };
    // 図の面に垂直な成分
    let off = |q: [f64; 3]| if xz { q[1] } else { q[0] };
    // 穴あきの鏡は穴で分かれた多角形ごとに 1 つ（名前・面は同じ）
    let solids: Vec<Value> = sc
        .solids
        .iter()
        .flat_map(|sd| {
            scene::solid_sections(sd, n, xz).into_iter().map(move |pts| {
                json!({
                    "name": sd.name,
                    "kind": match sd.kind { scene::SolidKind::Glass => "glass", scene::SolidKind::Mirror => "mirror" },
                    "material": sd.material,
                    "surfaces": [face_no(sd.front.surf), face_no(sd.back.surf)],
                    "pts": pts.into_iter().map(pr).collect::<Vec<_>>(),
                })
            })
        })
        .collect();
    let plates: Vec<Value> = sc
        .plates
        .iter()
        .map(|pl| {
            json!({
                "name": pl.name,
                "kind": match pl.kind {
                    scene::PlateKind::Image => "image",
                    scene::PlateKind::Object => "object",
                    scene::PlateKind::Paraxial => "paraxial",
                    scene::PlateKind::Sensor => "sensor",
                    scene::PlateKind::Evaluation => "evaluation",
                },
                "surface": face_no(pl.face.surf),
                "pts": pl.section(xz, n).into_iter().map(pr).collect::<Vec<_>>(),
            })
        })
        .collect();
    let rays: Vec<Value> = sc
        .rays
        .iter()
        .filter(|r| r.points.len() >= 2)
        .map(|r| {
            let mut o = json!({
                "field": r.field + 1, "wave": r.wave + 1, "cfg": r.cfg, "px": r.px, "py": r.py, "vig": r.vig, "err": r.err,
                "pts": r.points.iter().map(|&q| pr(q)).collect::<Vec<_>>(),
            });
            // 機構部品に切られる点の位置（mech_clip が切ならそこから後ろを薄く、入なら光線はそこで終わる）
            if let Some(k) = r.faint {
                o["faint"] = json!(k);
            }
            o
        })
        .collect();
    // 機構部品: 輪の壁の断面の四角
    let mechs: Vec<Value> = sc
        .mechs
        .iter()
        .map(|m| {
            json!({
                "name": m.name,
                "quads": m.section(xz).into_iter().map(|q| q.into_iter().map(pr).collect::<Vec<_>>()).collect::<Vec<_>>(),
            })
        })
        .collect();
    let fr = s.frames();
    // 面の頂点（無視する面・無限遠の物体面は null）と半径
    let surfaces: Vec<Value> = (0..s.surfaces.len())
        .map(|j| {
            let d = &s.surfaces[j];
            json!({
                "vertex": fr.surf[j].map(|f| pr(f.o)),
                "stop": j == s.stop(),
                "mirror": d.is_mirror(),
                "semi": d.semi,
                "t": d.t,
                "depth": fr.surf[j].map(|f| off(f.o)),
                // 向きは図の面の 2 つの成分と、図の面に垂直な成分
                "axis": sc.axes.get(j).copied().flatten().map(|a| {
                    let [h, v] = pr(a.dir);
                    [h, v, off(a.dir)]
                }),
            })
        })
        .collect();
    // 光軸がブロック（プリズム）に入る点・出る点（寸法線の端。場面の点なので、展開した図では展開した位置）
    let ports: Vec<Value> = sc
        .ports
        .iter()
        .map(|q| json!({ "surface": q.surf, "out": q.out, "pt": pr(q.p), "depth": off(q.p) }))
        .collect();
    json!({
        "solids": solids, "plates": plates, "mechs": mechs, "rays": rays, "surfaces": surfaces, "units": units_json(s),
        "configs": sc.configs, "plane": if xz { "xz" } else { "yz" }, "ports": ports,
    })
}
