//! レイアウトの描き方の設定（CLI の `layout` と serve の `layout`・`layout_export` で共通）
//!
//! 光線の選び方（[`RaySel`]）と書き出しの形（[`Draw`]）の既定値・範囲はここだけに書く。CLI は旗から、serve は params
//! の JSON からこの型を作り、同じ関数で場面と書き出しの設定にする。

use lensbench_core::math::{mm, mv, sub, transpose};
use lensbench_core::system::Frame;
use lensbench_core::{Error, Result, System};
use lensbench_export::d2::{self, ColorBy, Plane};
use lensbench_export::mesh;
use lensbench_export::scene::{self, Fan};
use lensbench_project::motions::MotionPos;

/// 光線の本数の範囲
pub const RAYS: (usize, usize) = (1, 200);
/// PNG の幅の範囲 [px]
pub const WIDTH: (u32, u32) = (100, 20000);
/// 周の分割の範囲
pub const SEGMENTS: (usize, usize) = (4, 1024);
/// 半径の分割の範囲
pub const RINGS: (usize, usize) = (1, 256);

/// 見る面: 断面図（yz・xz）か 3D
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum View {
    #[default]
    #[serde(rename = "yz")]
    YZ,
    #[serde(rename = "xz")]
    XZ,
    #[serde(rename = "3d")]
    D3,
}

impl std::str::FromStr for View {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<View, String> {
        match s.to_ascii_lowercase().as_str() {
            "3d" => Ok(View::D3),
            x => match x.parse::<Plane>()? {
                Plane::YZ => Ok(View::YZ),
                Plane::XZ => Ok(View::XZ),
            },
        }
    }
}

impl View {
    /// 断面図の面（3D なら yz）
    pub fn plane(self) -> Plane {
        match self {
            View::XZ => Plane::XZ,
            _ => Plane::YZ,
        }
    }
}

/// 視野・波長の選び方: 全部か、番号（1 始まり）の並び。系に無い番号は誤り。`Present` は描く系ごとに、その系にある番号
/// だけを使い、1 つも無ければ省略と同じ（視野・波長の数の違う系をまたいで同じ選びを使う GUI の図。文字の形は無い）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pick {
    All,
    List(Vec<usize>),
    Present(Vec<usize>),
}

impl std::str::FromStr for Pick {
    type Err = String;
    /// "all" か、カンマ区切りの番号
    fn from_str(s: &str) -> std::result::Result<Pick, String> {
        if s.trim().eq_ignore_ascii_case("all") {
            return Ok(Pick::All);
        }
        s.split(',')
            .map(|t| t.trim().parse().map_err(|_| format!("number {t}")))
            .collect::<std::result::Result<_, _>>()
            .map(Pick::List)
    }
}

/// 描く光線の選び方
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RaySel {
    /// 視野（None で全視野）
    pub fields: Option<Pick>,
    /// 波長（None で主波長だけ）
    pub waves: Option<Pick>,
    /// 光線の並び（None で 3D は円周、xz 面は x の扇、ほかは y の扇）
    pub fan: Option<Fan>,
    /// 光線の本数（None で円周は 12、ほかは 7）
    pub rays: Option<usize>,
    pub first: Option<usize>,
    pub last: Option<usize>,
    /// 光路に沿って展開する（2D だけ）
    pub unfold: bool,
    /// 像面まで届く光線だけを描く（[`scene::Options::whole_rays`]）
    pub whole_rays: bool,
}

fn index0(v: &Option<Pick>, n: usize, what: &str) -> Result<Option<Vec<usize>>> {
    if let Some(Pick::Present(v)) = v {
        let v: Vec<usize> = (v.iter().filter(|k| (1..=n).contains(*k)).map(|k| k - 1)).collect();
        return Ok((!v.is_empty()).then_some(v));
    }
    v.as_ref()
        .map(|v| match v {
            Pick::All => Ok((0..n).collect()),
            Pick::List(v) | Pick::Present(v) => v
                .iter()
                .map(|&k| {
                    if k >= 1 && k <= n {
                        Ok(k - 1)
                    } else {
                        Err(Error::Invalid(format!("no {what} {k} (1 to {n})")))
                    }
                })
                .collect(),
        })
        .transpose()
}

impl RaySel {
    /// 系 s を view で描く場面の設定
    pub fn options(&self, s: &System, view: View) -> Result<scene::Options> {
        if self.unfold && view == View::D3 {
            return Err(Error::Invalid(
                "unfold is only for 2D (plane yz or xz)".into(),
            ));
        }
        let fan = self.fan.unwrap_or(match view {
            View::D3 => Fan::Ring,
            View::XZ => Fan::X,
            View::YZ => Fan::Y,
        });
        let n0 = if fan == Fan::Ring { 12 } else { 7 };
        Ok(scene::Options {
            fields: index0(&self.fields, s.fields.len(), "field")?,
            waves: index0(&self.waves, s.wavelengths.len(), "wavelength")?,
            fan,
            rays: self.rays.unwrap_or(n0).clamp(RAYS.0, RAYS.1),
            first: self.first,
            far: false,
            last: self.last,
            unfold: self.unfold,
            sensor: None,
            eval: None,
            whole_rays: self.whole_rays,
        })
    }
}

/// 書き出しの形
#[derive(Clone)]
pub struct Draw {
    /// 2D の面（3D の書き出しでは使わない）
    pub plane: Plane,
    /// 光線の色分け（None で重ね描きなら構成ごと、ほかは視野ごと）
    pub color: Option<ColorBy>,
    /// PNG の幅（None で既定）
    pub width: Option<u32>,
    /// 周の分割（None で既定）
    pub segments: Option<usize>,
    /// 半径の分割（None で既定）
    pub rings: Option<usize>,
    /// 光線の管の半径 [mm]
    pub tube: Option<f64>,
    /// 機構部品を取った STEP の詳しい形（None で簡易外形）
    pub mech_detail: Option<lensbench_export::detail::Details>,
    /// 2D の注記（品の名前・型番、空気の間隔・全長の寸法）
    pub notes: NoteSel,
    /// 注記の文字の高さ [px]（横幅 1600 px の図で。None で既定）
    pub note_size: Option<f64>,
    /// 寸法の小数の桁（None で既定）
    pub note_digits: Option<usize>,
    /// SVG・PNG の地
    pub background: d2::Background,
}

/// 2D の注記に書くもの
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct NoteSel {
    /// 品（ブロックの id・カタログの型番・機構部品の名前）を引き出し線で
    pub labels: bool,
    /// 空気の間隔と全長を寸法線で
    pub dims: bool,
}

impl NoteSel {
    pub fn any(self) -> bool {
        self.labels || self.dims
    }
}

impl std::str::FromStr for NoteSel {
    type Err = String;
    /// `labels`・`dims` のカンマ区切りか `all`・`none`
    fn from_str(t: &str) -> std::result::Result<NoteSel, String> {
        let mut n = NoteSel::default();
        for w in t.split(',').map(str::trim).filter(|w| !w.is_empty()) {
            match w.to_ascii_lowercase().as_str() {
                "labels" => n.labels = true,
                "dims" => n.dims = true,
                "all" => {
                    n = NoteSel {
                        labels: true,
                        dims: true,
                    }
                }
                "none" => n = NoteSel::default(),
                _ => return Err(format!("notes {w} must be labels, dims, all or none")),
            }
        }
        Ok(n)
    }
}

/// 像面の検出器のブロック det（[`crate::load::ReadFile::detector`]）のセンサの外形（[`scene::Options::sensor`]）。
/// 系を読み直さずに、カタログのカメラの参照だけを lens_catalog で値に置き換える。検出器・センサが無ければ None、
/// 読めなければ理由を notes に足して None（カタログの品の値の出どころの注意も notes に）
pub fn sensor(
    det: Option<&serde_json::Value>,
    lens_catalog: &[std::path::PathBuf],
    notes: &mut Vec<String>,
) -> Option<scene::Sensor> {
    let mut d = det?.clone();
    d.get("sensor")?;
    let mut got = Vec::new();
    let r = lensbench_project::device_ref::resolve_value(
        &mut d,
        || lensbench_project::Registered::load(lens_catalog),
        &mut got,
    )
    .and_then(|()| lensbench_analysis::detector::DetectorPixels::from_block(&d));
    match r {
        Ok(Some(p)) => {
            notes.extend(got);
            Some(scene::Sensor {
                size: p.size_mm(),
                name: if p.id.is_empty() {
                    "sensor".into()
                } else {
                    p.id
                },
            })
        }
        Ok(None) => None,
        Err(e) => {
            notes.push(format!("the sensor of the detector is not used: {e}"));
            None
        }
    }
}

/// 寸法の小数の桁の既定
pub fn default_note_digits() -> usize {
    lensbench_export::notes::Notes::default().digits
}

/// 注記の文字の高さの範囲 [px]
pub const NOTE_SIZE: (f64, f64) = (4.0, 200.0);
/// 寸法の小数の桁の上限
pub const NOTE_DIGITS: usize = 6;

/// 注記の文字の高さと桁の範囲を確かめる（範囲の外は誤り）
pub fn check_notes(size: Option<f64>, digits: Option<usize>) -> std::result::Result<(), String> {
    if let Some(v) = size.filter(|v| !(NOTE_SIZE.0..=NOTE_SIZE.1).contains(v)) {
        return Err(format!(
            "note_size must be {}..{} px (got {v})",
            NOTE_SIZE.0, NOTE_SIZE.1
        ));
    }
    if let Some(v) = digits.filter(|&v| v > NOTE_DIGITS) {
        return Err(format!("note_digits must be 0..{NOTE_DIGITS} (got {v})"));
    }
    Ok(())
}

/// 部品表の置いた品ごとの行（[`crate::defs::bom::placements`]）から、引き出し線で書く品の文字（`id: メーカー 型番`。
/// 特注は id だけ、id の無い特注の品は書かない。id の無いカタログの品は `メーカー 型番`）
pub fn note_labels(placed: &[crate::defs::bom::BomRow]) -> Vec<lensbench_export::notes::NoteLabel> {
    use lensbench_project::bom::Origin;
    placed
        .iter()
        .filter_map(|r| {
            let part = match r.origin {
                Origin::Catalog => format!("{} {}", r.vendor, r.part).trim().to_string(),
                Origin::Custom => String::new(),
            };
            let named = !r.at.is_empty() && !r.positional;
            let text = match (!named, part.is_empty()) {
                (true, true) => return None,
                (true, false) => part,
                (false, true) => r.at.clone(),
                (false, false) if r.at.eq_ignore_ascii_case(&r.part) => part,
                (false, false) => format!("{}: {part}", r.at),
            };
            let mech = r.surfaces.is_none() && r.spans.is_empty() && is_mech_kind(&r.kind);
            Some(lensbench_export::notes::NoteLabel {
                text,
                surfs: r.spans.clone(),
                mech: mech.then(|| r.at.clone()),
            })
        })
        .collect()
}

/// 機構部品の種類か（[`lensbench_project::catalog_spec::ItemKind::is_mech`] と同じ）
fn is_mech_kind(k: &str) -> bool {
    matches!(
        k,
        "tube" | "cage_plate" | "mount" | "rod" | "spacer" | "retaining_ring" | "adapter"
    )
}

impl Default for Draw {
    fn default() -> Draw {
        Draw {
            plane: Plane::YZ,
            color: None,
            width: None,
            segments: None,
            rings: None,
            tube: None,
            mech_detail: None,
            notes: NoteSel::default(),
            note_size: None,
            note_digits: None,
            background: d2::Background::White,
        }
    }
}

impl Draw {
    /// 色分け（overlay は構成を重ね描きするか）
    pub fn color(&self, overlay: bool) -> ColorBy {
        self.color.unwrap_or(if overlay {
            ColorBy::Config
        } else {
            ColorBy::Field
        })
    }

    /// 2D・3D の書き出しの設定
    pub fn options(&self, overlay: bool) -> Result<(d2::Options2D, mesh::Options3D)> {
        if let Some(t) = self.tube {
            if !(t > 0.0 && t.is_finite()) {
                return Err(Error::Invalid("tube must be a positive number [mm]".into()));
            }
        }
        let (a, b) = (d2::Options2D::default(), mesh::Options3D::default());
        let color = self.color(overlay);
        let segments = self
            .segments
            .unwrap_or(a.segments)
            .clamp(SEGMENTS.0, SEGMENTS.1);
        Ok((
            d2::Options2D {
                plane: self.plane,
                color,
                width: self.width.unwrap_or(a.width).clamp(WIDTH.0, WIDTH.1),
                segments,
                notes: self.notes.any().then(|| {
                    let d = lensbench_export::notes::Notes::default();
                    lensbench_export::notes::Notes {
                        labels: Vec::new(),
                        gaps: self.notes.dims,
                        size: self
                            .note_size
                            .unwrap_or(d.size)
                            .clamp(NOTE_SIZE.0, NOTE_SIZE.1),
                        digits: self.note_digits.unwrap_or(d.digits).min(NOTE_DIGITS),
                        ..d
                    }
                }),
                background: self.background,
            },
            mesh::Options3D {
                segments,
                rings: self.rings.unwrap_or(b.rings).clamp(RINGS.0, RINGS.1),
                tube: self.tube,
                color,
                mech_detail: self.mech_detail.clone(),
            },
        ))
    }
}

/// 重ね描きの構成の並びの、場面を見ている系の大域座標へ移す変換（[`scene::Scene::place`]。要らない構成は None）。
///
/// グローバル座標の基準の面（`glrs`）が像面などだと、基準の面の場所は BS の経路・光束ごとに違うので、そのまま重ねると同じ
/// 部品が別の場所に 2 つ描かれる。経路と光束はどれも同じ最初の面から始まるので、最初の面を合わせる。合わせる先は、
/// 見ている系 view（無ければ経路 path の構成か、並びの初め）。状態も重ねるなら状態ごとに、経路 path の構成（無ければ
/// その状態の初めの経路）。状態だけ・.zmx のコンフィグの重ね描きは、基準の面を合わせたまま（OpticStudio と同じ）
pub fn placements(
    systems: &[(String, System)],
    sel: &crate::load::Overlay,
    view: Option<&System>,
    path: Option<&str>,
) -> Vec<Option<Frame>> {
    let n = systems.len();
    if sel.paths.is_none() && sel.beams.is_none() || systems.iter().all(|x| x.1.glrs == 1) {
        return vec![None; n];
    }
    // 名前は「状態/経路」（crate::load::overlay_in）。経路の名前に / は無い
    let split = |k: usize| systems[k].0.rsplit_once('/').unwrap_or(("", &systems[k].0));
    let first = |s: &System| s.frames().surf.iter().skip(1).flatten().next().copied();
    let at: Vec<Option<Frame>> = systems.iter().map(|x| first(&x.1)).collect();
    let to = |k: usize| {
        if sel.states.is_none() {
            if let Some(s) = view {
                return first(s);
            }
        }
        let same = |i: &usize| sel.states.is_none() || split(*i).0 == split(k).0;
        let named = |i: &usize| path.is_some_and(|p| split(*i).1.eq_ignore_ascii_case(p));
        let i = (0..n)
            .filter(same)
            .find(named)
            .or_else(|| (0..n).find(same))?;
        at[i]
    };
    (0..n)
        .map(|k| {
            let (a, b) = (at[k]?, to(k)?);
            // 構成の座標 → 最初の面の局所座標 → 合わせる先の座標
            let r = mm(&b.r, &transpose(&a.r));
            Some(Frame {
                o: sub(b.o, mv(&r, a.o)),
                r,
            })
        })
        .collect()
}

/// 構成ごとのずらし dx,dy,dz（3 つでなければ誤り）
pub fn offset(v: &[f64]) -> Result<[f64; 3]> {
    match v {
        [a, b, c] => Ok([*a, *b, *c]),
        _ => Err(Error::Invalid("offset takes 3 values dx,dy,dz".into())),
    }
}

/// 動画（動きに沿って位置を変えたレイアウト）のコマの取り方。コマは動きの表の始めから終わりまでの等間隔（補間の横軸で）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Movie {
    /// 動きの名前
    pub motion: String,
    /// コマの数（片道）
    pub frames: usize,
    /// 1 秒のコマ数（GIF）
    pub fps: f64,
}

/// 重ね描きと動画を一緒に頼んだときの誤り
pub const MOVIE_OVERLAY: &str = "a movie can't be made when configurations are overlaid";

/// コマの数の既定
pub const MOVIE_FRAMES: usize = 30;
/// 1 秒のコマ数の既定
pub const MOVIE_FPS: f64 = 15.0;
/// コマの数の範囲
pub const MOVIE_FRAME_RANGE: (usize, usize) = (2, 1000);
/// 1 秒のコマ数の範囲（多くの表示の道具は 1 コマ 0.02 秒より短い GIF を遅くする）
pub const MOVIE_FPS_RANGE: (f64, f64) = (0.1, 50.0);

impl Movie {
    /// 省いた数は既定に。範囲の外は誤り
    pub fn new(
        motion: String,
        frames: Option<usize>,
        fps: Option<f64>,
    ) -> std::result::Result<Movie, String> {
        let (frames, fps) = (frames.unwrap_or(MOVIE_FRAMES), fps.unwrap_or(MOVIE_FPS));
        let (a, b) = MOVIE_FRAME_RANGE;
        if !(a..=b).contains(&frames) {
            return Err(format!("frames must be {a}..{b} (got {frames})"));
        }
        let (a, b) = MOVIE_FPS_RANGE;
        if !(a..=b).contains(&fps) {
            return Err(format!("fps must be {a}..{b} (got {fps})"));
        }
        Ok(Movie {
            motion,
            frames,
            fps,
        })
    }

    /// コマごとの位置と、図に書く字。`now` は今の位置で、ほかの動きと絞りはそのまま
    pub fn positions(
        &self,
        p: Option<&lensbench_project::Project>,
        now: &[MotionPos],
    ) -> Result<Vec<(Vec<MotionPos>, String)>> {
        let none = || Error::from("a movie needs a project with motions");
        let p = p.ok_or_else(none)?;
        let Some(m) = p.motion(&self.motion) else {
            let names: Vec<&str> = p.motions.iter().map(|m| m.name.as_str()).collect();
            return Err(match names.is_empty() {
                true => none(),
                false => Error::from(format!("no motion {} ({})", self.motion, names.join(", "))),
            });
        };
        let last = (self.frames - 1) as f64;
        Ok((0..self.frames)
            .map(|i| {
                let at = m.at_fraction(i as f64 / last);
                let mut all: Vec<_> = now.iter().filter(|x| x.name != m.name).cloned().collect();
                all.push(MotionPos {
                    name: m.name.clone(),
                    at,
                });
                let unit = m.axis.unit();
                let at = at.map_or("∞".into(), |x| {
                    format!("{}{unit}", lensbench_core::text::fmt_sig(x, 4))
                });
                (all, format!("{}: {at}", m.name))
            })
            .collect())
    }
}
