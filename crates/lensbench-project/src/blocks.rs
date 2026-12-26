//! ブロックごとの展開（玉・空気・絞り・鏡・面の並び・.zmx・ユーザーカタログ・群）。展開の途中の状態 `Ctx`

use super::*;
use crate::mirror_block::mirror_spec_surface;
use crate::zmx_links::ZmxLinks;
use lensbench_core::sync::LockExt;
/// 登録されたカタログを引く口: (メーカー, 型番) → .zmx の本文か、lensbench 形式のカタログのファイル
pub trait CatalogAccess {
    /// .zmx の本文（.zmx・ZMF・lbcat のカタログの品）
    fn zmx(&self, vendor: &str, part: &str) -> lensbench_core::Result<String>;
    /// 品を持つ lensbench 形式のカタログのファイル（無ければ None）
    fn item_file(&self, _vendor: &str, _part: &str) -> Option<PathBuf> {
        None
    }
}

/// .zmx の本文だけを引く関数もカタログの口
impl<F: Fn(&str, &str) -> lensbench_core::Result<String>> CatalogAccess for F {
    fn zmx(&self, vendor: &str, part: &str) -> lensbench_core::Result<String> {
        self(vendor, part)
    }
}

/// レンズカタログを引く口
pub type CatalogLookup<'a> = &'a dyn CatalogAccess;

/// 機構部品の詳しい形の STEP のファイルを引く関数: (品の名前, STEP の公式の URL) → 手元のファイル
/// （lensbench-cad の `cached_step` は取った STEP のキャッシュから引く）
pub type StepLookup<'a> = &'a (dyn Fn(&str, &str) -> Option<PathBuf> + Sync);

/// 展開の環境（既定はフォルダ・カタログ・STEP の口なし）
#[derive(Default)]
pub struct Env<'a> {
    /// 相対パスの基準（プロジェクトファイルのフォルダ）
    pub base: PathBuf,
    pub glass_dirs: Vec<PathBuf>,
    pub catalog: Option<CatalogLookup<'a>>,
    /// カタログの機構部品の詳しい形の STEP（[`lensbench_core::mech::MechPart::step`]）を引く口。None なら引かない
    /// （描画・書き出しは簡易外形。以前はキャッシュのフォルダをこのクレートの中で決めて探していた）
    pub step_files: Option<StepLookup<'a>>,
}

impl<'a> Env<'a> {
    /// プロジェクトファイル path の環境（相対パスはそのフォルダから。STEP は引かない）
    pub fn for_file(
        path: &Path,
        glass_dirs: &[PathBuf],
        catalog: Option<CatalogLookup<'a>>,
    ) -> Env<'a> {
        Env::in_dir(path.parent().unwrap_or(Path::new("")), glass_dirs, catalog)
    }

    /// 相対パスをフォルダ base から引く環境（STEP は引かない）
    pub fn in_dir(
        base: &Path,
        glass_dirs: &[PathBuf],
        catalog: Option<CatalogLookup<'a>>,
    ) -> Env<'a> {
        Env {
            base: base.to_path_buf(),
            glass_dirs: glass_dirs.to_vec(),
            catalog,
            step_files: None,
        }
    }
}

pub(crate) struct Ctx<'a, 'b> {
    pub(crate) env: &'a Env<'b>,
    /// 展開しているプロジェクト（合流の先の BS の置き方を集めるため）
    pub(crate) project: &'a Project,
    pub(crate) cache: Option<&'a SourceCache>,
    /// 相対パスの基準（ユーザーカタログの項目の中ではカタログのフォルダ）
    pub(crate) base: PathBuf,
    /// 展開中のファイル・ユーザーカタログの項目（外側の展開から受けたものが先）。品と取り込んだプロジェクトの
    /// 両方の循環をここで見つける
    pub(crate) loading: Vec<Loading>,
    /// loading の品（この展開で積んだもの）ごとの、品を置いた所（取り込みのブロックの木の道。品の中の品は空）。
    /// BS の鍵（`split_key`）で、同じ品を置いた所を分ける
    pub(crate) item_at: Vec<String>,
    /// loading のうち外側の展開から受けた数（この展開で積んだ項目は後ろ）
    pub(crate) outer: usize,
    pub(crate) sf: Vec<Surface>,
    /// sf の各面の出どころ（[`SurfOrigin`]: 面を足したブロック、往路・復路、.zmx の元の面）。sf と同じ長さ
    pub(crate) map: Vec<SurfOrigin>,
    /// 面を覚えた id のあるブロック・群（覚えた順）。玉・群のパラメータの順
    pub(crate) noted: Vec<String>,
    /// 裏返して置いた玉の数（[`SurfOrigin::flip`] の番号）
    pub(crate) nflip: usize,
    /// 今入っている、偏心・傾けた・空気で残すブロックの深さ（[`Ctx::placed`]。中に `at` の玉は置けない）
    pub(crate) moved_in: usize,
    /// 鏡の後で面を裏返せなかった最初の誤り（裏返しに対応しない利用者定義の面）。ブロックを足し終えたら返す
    pub(crate) flip_err: Option<lensbench_core::Error>,
    /// zmx ブロックの取り込みごとの、元の系のピックアップ
    /// zmx ブロックごとのピックアップと厚さのソルブ
    pub(crate) zpicks: Vec<ZmxLinks>,
    /// 物体面の後の、最初の面までの距離（最初のブロックの前の空気）
    pub(crate) lead: f64,
    /// 鏡の数の偶奇（−1 なら光は −z へ進む）
    pub(crate) parity: f64,
    /// 系のガラス（プロジェクトのカタログ＋玉・ユーザーカタログで足したもの）。足す名前がなければ共有のまま
    pub(crate) glasses: std::sync::Arc<HashMap<String, Glass>>,
    /// プリズムの光軸をたどる屈折率の条件: 主波長 [µm]・温度 [°C]・気圧 [atm]・空気に合わせるか（系と同じ）
    pub(crate) axis_wave: (f64, f64, f64, bool),
    /// ユーザーカタログの `coatings`（TABLE 膜）
    pub(crate) coats: HashMap<String, lensbench_core::coating::Table>,
    pub(crate) nstop: usize,
    /// id のある空気のブロックが入った面（id, 面番号, 向き）。差し替え探索の間隔の変数にする
    pub(crate) gaps: Vec<Gap>,
    /// id の無い空気の名前（[`crate::auto_air`]）
    pub(crate) auto_airs: HashMap<NodePath, String>,
    /// 外して空気で残したブロック
    pub(crate) kept: crate::kept::KeptAir,
    /// ビームスプリッターの経路
    pub(crate) split: SplitState,
    /// 光束の `turn`（玉の面で折り返す）
    pub(crate) turn: TurnState,
    /// 枠付きのユーザーカタログの品（名前, 枠）。品の面は [`SurfOrigin::frame`] の番号で引く（面を巻き戻せば品も外れる）
    pub(crate) frames: Vec<(String, MechSpec)>,
    /// 取り込んだ .zmx の環境（パス, 温度, 気圧, 補正, 膜ファイル）。プロジェクトの環境と違えば注意を出す。
    /// 膜ファイルは展開した系の膜ファイルになる
    pub(crate) zenv: Vec<(String, f64, f64, bool, Option<std::path::PathBuf>)>,
    /// 置いたカタログの品の膜（品のカタログの膜ファイルと、品が使う膜の名前）。系に膜ファイルが無ければ最初のものを使い、
    /// あって品の膜がそこに無ければ注意（[`crate::zmx_links::coating_file`]）
    pub(crate) placed_items: Vec<crate::part_source::PlacedItem>,
    /// 取り込んだプロジェクト・系ファイルの膜の実測表のファイル（展開した系の `coating_tables` の先頭に、取り込んだ順）
    pub(crate) import_tables: Vec<std::path::PathBuf>,
    /// プロジェクトの木のブロック（アドレス）とその位置（[`node_paths`]）。木の外（ユーザーカタログの品の中、写した BS の腕）は無い
    pub(crate) nodes: HashMap<usize, NodePath>,
    /// たどっている木のブロック（外から内へ。アドレス）。足した面の出どころ [`SurfOrigin::leaf`] は最後のもの
    pub(crate) leaf: Vec<usize>,
    /// 誤りが起きたいちばん内の木のブロック（[`ExpandError::block`]）
    pub(crate) failed: Option<NodePath>,
    /// 展開の注意（取り込んだ系のガラスの名前の付け替えなど）。系の import_notes へ
    pub(crate) notes: Vec<String>,
    /// 経路の終わり（像面）に置いた検出器のブロック（最上位の並びか BS の口の先の並びの最後。面は足さない）
    pub(crate) end_detector: Option<DetectorBlock>,
    /// カタログの品の中のブロック（アドレス）の鍵（[`Ctx::seat_item`]）
    pub(crate) inside: HashMap<usize, String>,
    /// 往路で面の並びのブロック（[`Ctx::block_key`]）の前にあった媒質。復路で並びを逆にするときの最後の面の後の媒質
    pub(crate) media: HashMap<String, Material>,
    /// 往路で通したプリズム（[`Ctx::block_key`] → 置き方と順）。復路で同じ面をたどる
    pub(crate) prisms: crate::prism::Prisms,
    /// 往路で偏心・傾きをつけた群（[`Ctx::block_key`]）の戻りの座標ブレークの (dx2, dy2, t2, tail)（[`Ctx::placed`]）。
    /// 復路で群を逆にたどるときに同じ点へ戻る
    pub(crate) group_ret: HashMap<String, [f64; 4]>,
}

/// 品の枠（向きを当てる前）と向き
pub(crate) type ItemFrame = Option<(MechSpec, bool)>;

pub(crate) fn is_air(m: &Material) -> bool {
    m.is_air()
}

/// 名前（膜の反射の反対側の媒質など）が空気か
pub(crate) fn is_air_name(m: &str) -> bool {
    m.trim().is_empty() || m.trim().eq_ignore_ascii_case("AIR")
}

/// 結晶板の面の元（波長板の面の半直径・開口を写した平面の標準面）
pub(crate) fn plate_face(s: &Surface) -> Surface {
    Surface {
        semi: s.semi,
        semi_auto: s.semi_auto,
        ap: s.ap,
        ..Default::default()
    }
}

/// cos・sin の丸め誤差（6e-17 など）を 0・±1 に
pub(crate) fn round_unit(v: f64) -> f64 {
    if v.abs() < 1e-15 {
        0.0
    } else if (v.abs() - 1.0).abs() < 1e-15 {
        v.signum()
    } else {
        v
    }
}

/// 強度透過率 T の板の外側の面 1 つの理想膜（√T。OpticStudio の I.xx と同じ書き方で、1 は I.99999999）
pub(crate) fn ideal_face(t: f64) -> String {
    let f = (t.sqrt() * 1e8).floor().min(99_999_999.0) as u64;
    format!("I.{f:08}")
}

/// (dx, dy, tx, ty, tz) の座標ブレーク
pub(crate) fn cb(d: [f64; 5], order: u8, t: f64) -> Surface {
    Surface {
        form: Form::CoordBrk { cb: d, order },
        mat: "-".into(),
        t,
        ..Default::default()
    }
}

impl<'a, 'b> Ctx<'a, 'b> {
    /// 複屈折材の波長板（`waveplate` の `material`・`plates`）を、厚さのある結晶板の面（入口・出口）に置き換える。
    /// 板ごとに入口（後ろは常光の材料、厚さは板の厚さ、結晶軸は面内で遅い軸の向き）と出口（後ろは次の板の材料か空気）。
    /// 外側の 2 面の膜は波長板の面の `coat`、無ければ透過率から理想膜（1 面あたり √T、T = 1 は I.99999999）
    pub(crate) fn crystal_plates(&self, v: Vec<Surface>) -> lensbench_core::Result<Vec<Surface>> {
        let mut out = Vec::with_capacity(v.len());
        for s in v {
            let Some(r0) = s.retarder.as_ref().filter(|r| !r.plates.is_empty()) else {
                out.push(s);
                continue;
            };
            if s.before.is_some() {
                return Err("tilt is not supported on a birefringent waveplate".into());
            }
            let mut r = r0.clone();
            r.resolve(&self.glasses)?;
            let coat = if !s.coat.is_empty() {
                s.coat.clone()
            } else {
                ideal_face(r.tx * r.tx)
            };
            let n = r.plates.len();
            for (i, p) in r.plates.iter().enumerate() {
                // 結晶軸（光学軸）は異常光の向き: ne > no なら遅い軸 = 速い軸 + 90°
                let fast = r.axis_deg + p.axis_deg;
                let oa = if p.dn(r.wl0) > 0.0 { fast + 90.0 } else { fast }.to_radians();
                let axis = [round_unit(oa.cos()), round_unit(oa.sin()), 0.0];
                out.push(Surface {
                    mat: Material::Glass(p.material.clone()),
                    t: p.thickness,
                    stop: s.stop && i == 0,
                    coat: if i == 0 { coat.clone() } else { String::new() },
                    comment: if i == 0 {
                        s.comment.clone()
                    } else {
                        String::new()
                    },
                    bire: Some(lensbench_core::surface::Bire::In {
                        mode: 2,
                        axis,
                        ne: Vec::new(),
                    }),
                    ..plate_face(&s)
                });
                let last = i + 1 == n;
                out.push(Surface {
                    mat: if last {
                        Material::Air
                    } else {
                        Material::Glass(r.plates[i + 1].material.clone())
                    },
                    t: if last { s.t } else { 0.0 },
                    coat: if last { coat.clone() } else { String::new() },
                    bire: Some(lensbench_core::surface::Bire::Out),
                    ..plate_face(&s)
                });
            }
        }
        Ok(out)
    }

    /// 面をそのまま足す（出どころなし）
    pub(crate) fn put(&mut self, s: Surface) {
        self.sf.push(s);
        self.map.push(SurfOrigin {
            leaf: self.cur_leaf(),
            ..Default::default()
        });
    }

    /// 今たどっている木のいちばん内のブロック（アドレス、無ければ 0）
    pub(crate) fn cur_leaf(&self) -> usize {
        self.leaf.last().copied().unwrap_or(0)
    }

    /// b が木のブロックなら、たどっている間は面の出どころにする（f の後に外す）
    pub(crate) fn in_node<T>(
        &mut self,
        b: &Block,
        f: impl FnOnce(&mut Self) -> lensbench_core::Result<T>,
    ) -> lensbench_core::Result<T> {
        let k = b as *const Block as usize;
        let on = self.nodes.contains_key(&k);
        if on {
            self.leaf.push(k);
        }
        let r = f(self);
        if on {
            // 誤りはいちばん内のブロックで覚える（外へ戻る間は上書きしない）
            if r.is_err() && self.failed.is_none() {
                self.failed = self.nodes.get(&k).cloned();
            }
            self.leaf.pop();
        }
        r
    }

    /// 空気が入る面（gap の前に呼ぶ）。id が無ければ [`crate::auto_air`] の名前で（付かない空気は覚えない）
    pub(crate) fn note_gap(&mut self, id: &str, t: f64) {
        let name = match id {
            "" => {
                let node = self.nodes.get(&self.cur_leaf());
                node.and_then(|n| self.auto_airs.get(n)).cloned()
            }
            _ => Some(id.to_string()),
        };
        if let Some(name) = name {
            self.gaps.push((name, self.sf.len(), self.parity, t));
        }
    }

    pub(crate) fn gap(&mut self, t: f64) {
        match self.sf.last_mut() {
            Some(s) => s.t += t * self.parity,
            None => self.lead += t,
        }
    }

    /// 面を z について裏返す（[`Surface::flip_z`]）。裏返せなければ最初の誤りを覚える（面の番号を付けて）
    pub(crate) fn flip(&mut self, s: &mut Surface) {
        if let Err(e) = s.flip_z() {
            if self.flip_err.is_none() {
                let j = self.sf.len() + 1;
                self.flip_err = Some(e.map_message(|e| format!("surface {j} after a mirror: {e}")));
            }
        }
    }

    /// 光の進む向きで書いた面を、今の向きに直して足す（厚さ・曲率・非球面）
    pub(crate) fn push(&mut self, mut s: Surface) {
        if self.parity < 0.0 {
            self.flip(&mut s);
            s.t = -s.t;
        }
        if s.stop {
            self.nstop += 1;
        }
        self.put(s);
    }

    /// いまの媒質（足した面の後の媒質。鏡・座標ブレークは前の媒質のまま。面が無ければ空気）
    pub(crate) fn medium(&self) -> Material {
        self.sf
            .iter()
            .rev()
            .map(|s| &s.mat)
            .find(|m| !matches!(m, Material::Mirror | Material::Inherit))
            .cloned()
            .unwrap_or_default()
    }

    /// 間隔を媒質で満たす: 前の面の後の媒質を空気から m に（液浸）
    /// 最後の面（後ろの座標ブレークを飛ばした面。媒質は座標ブレークを通して続く）
    fn last_medium_surface(&mut self) -> Option<&mut Surface> {
        self.sf.iter_mut().rev().find(|s| !s.is_coord_break())
    }

    fn fill_gap(&mut self, spec: &MediumSpec) -> lensbench_core::Result<()> {
        let m = spec.text();
        let mat = spec.material()?;
        let s = self
            .last_medium_surface()
            .ok_or("a gap filled with a medium needs a surface before it")?;
        if !s.mat.is_air() {
            return Err(format!(
                "a gap filled with {m}: the medium before it is not air (the gap after a mirror or a glass)"
            )
            .into());
        }
        s.mat = mat;
        Ok(())
    }

    /// 玉の中の鏡（裏面鏡・プリズムの反射）を足す: 形は鏡の前の向き、厚さ（次の面まで、光の進む向きで正）は鏡の後の向きで
    pub(crate) fn push_mirror(&mut self, mut s: Surface) {
        if self.parity < 0.0 {
            self.flip(&mut s);
        }
        self.parity = -self.parity;
        s.t *= self.parity;
        if s.stop {
            self.nstop += 1;
        }
        self.put(s);
    }

    /// sf の start 以降に鏡があるか。鏡を含む群の移動は枚数によらず断る:
    /// 偶数枚で向きが戻っても、出ていく軸が入ってくる軸からずれると間隔の補正では表せない
    pub(crate) fn has_mirror_since(&self, start: usize) -> bool {
        self.sf[start.min(self.sf.len())..]
            .iter()
            .any(|s| s.is_mirror())
    }

    /// 符号つきの長さ（光の進む向き）: 今の位置から n 面前までの厚さの和
    pub(crate) fn length_since(&self, start: usize) -> f64 {
        self.sf[start..].iter().map(|s| s.t).sum::<f64>() * self.parity
    }

    /// 最後に足した面を置き方の座標ブレークにする（[`SurfOrigin::placed`]）
    pub(crate) fn mark_placed(&mut self) {
        if let Some(m) = self.map.last_mut() {
            m.placed = true;
        }
    }

    /// 最後に足した面を置き方の戻りの座標ブレークにする（入口は span 面前、[`SurfOrigin::ret`]）
    pub(crate) fn mark_ret(&mut self, place: &Place, span: usize, t2: f64, tail: Option<f64>) {
        if let Some(m) = self.map.last_mut() {
            m.placed = true;
            m.ret = Some(PlacedRet {
                span,
                place: place.clone(),
                t2,
                tail,
            });
        }
    }

    /// OpticStudio の座標のままの要素（.zmx から取り込んだもの、鏡のあとは負の厚さ）を足す。
    /// sign は取り込み始めの向き。逆なら中身を丸ごと z について映す（形・厚さと、座標ブレーク・面の前後の x・y の傾き）
    /// ので、中の位置関係は取り込んだファイルのまま
    pub(crate) fn element(&mut self, e: &Element, sign: f64) {
        self.element_from(e, sign, None)
    }

    /// element と同じ。inst は zmx ブロックの取り込みの番号（面の出どころ = 要素の元の面番号から）
    pub(crate) fn element_from(&mut self, e: &Element, sign: f64, inst: Option<usize>) {
        if e.kind == Kind::Air {
            match self.sf.last_mut() {
                Some(s) => s.t += e.t * sign,
                None => self.lead += e.t * sign,
            }
            return;
        }
        for (i, s) in e.surfaces.iter().enumerate() {
            let mut s = s.clone();
            if sign < 0.0 {
                self.flip(&mut s);
                s.mirror_tilts();
                s.t = -s.t;
            }
            if s.is_mirror() {
                self.parity = -self.parity;
            }
            if s.stop {
                self.nstop += 1;
            }
            self.sf.push(s);
            self.map.push(SurfOrigin {
                zmx: inst.map(|k| (k, e.from + i)),
                leaf: self.cur_leaf(),
                ..Default::default()
            });
        }
    }

    /// id のあるブロックが sf の start から足した面を、玉・群の範囲として覚える。faces に展開の番号
    /// （[`FaceMods::site`]）があれば、その番号も残す
    pub(crate) fn note(&mut self, id: &str, faces: Option<&FaceMods>, start: usize) {
        self.note_to(id, faces, start, self.sf.len());
    }

    /// [`Self::note`] と同じ。範囲は sf の start から end の手前まで（光束の turn で前へ出た群は、その後に足した
    /// 群の前のブロックの戻りの面を入れない）
    pub(crate) fn note_to(&mut self, id: &str, faces: Option<&FaceMods>, start: usize, end: usize) {
        if let Some(k) = faces.map(|f| f.site).filter(|&k| k > 0) {
            let k = k - 1;
            for o in &mut self.map[start..end] {
                if !o.mods.contains(&k) {
                    o.mods.push(k);
                }
            }
        }
        if !id.is_empty() && end > start {
            for o in &mut self.map[start..end] {
                if !o.blocks.iter().any(|b| b == id) {
                    o.blocks.push(id.to_string());
                }
            }
            if !self.noted.iter().any(|b| b == id) {
                self.noted.push(id.to_string());
            }
        }
    }

    /// 往路のブロックを復路でたどる（鏡のあと）
    pub(crate) fn back_block(&mut self, b: &Block) -> lensbench_core::Result<()> {
        let start = self.sf.len();
        self.in_node(b, |c| c.back_block_inner(b))?;
        self.note(block_id(b), b.faces(), start);
        for o in &mut self.map[start..] {
            o.back = true;
        }
        Ok(())
    }

    pub(crate) fn back_block_inner(&mut self, b: &Block) -> lensbench_core::Result<()> {
        match b {
            Block::Air { id, t, medium } => {
                // 復路の間隔の媒質は、いま足した面（往路で間隔の後にあった面を戻ったもの）の後の媒質
                if let Some(m) = medium {
                    let m = m.material()?;
                    // 座標ブレークは媒質を持たないので、その前の面（媒質は座標ブレークを通して続く）
                    if let Some(s) = self.last_medium_surface().filter(|s| !s.is_mirror()) {
                        s.mat = m;
                    }
                }
                self.note_gap(id, *t);
                self.gap(*t)
            }
            Block::Stop {
                semi,
                aperture,
                place,
                ..
            } => {
                if !place.on {
                    return Ok(());
                }
                // 復路で絞りの面を通る位置（絞りにはしない）
                let s = Surface {
                    semi: *semi,
                    ap: crate::surf_ap(*aperture, *semi),
                    comment: "STOP (return)".into(),
                    ..Default::default()
                };
                self.back_placed(place, 0.0, &[s])?;
            }
            Block::Lens {
                source,
                reversed,
                place,
                at,
                ..
            } => {
                if at.is_some() {
                    return Err(
                        "a lens placed in global coordinates (at) can't be on the return path"
                            .into(),
                    );
                }
                let mut e = self.lens_element(source)?;
                if *reversed {
                    e = elements::reverse(&e)?;
                }
                let len = e.length();
                if !place.on {
                    if place.off == OffMode::Air {
                        self.keep_back(b, len);
                    }
                    return Ok(());
                }
                let mut r = elements::reverse_folded(&e)?;
                r.surfaces.iter_mut().for_each(|s| s.stop = false);
                self.back_placed(place, len, &r.surfaces)?;
            }
            Block::Surfaces {
                surfaces, place, ..
            } => {
                let v: Vec<Surface> = surfaces.iter().map(surf).collect::<Result<_, _>>()?;
                if v.iter().any(|s| s.bire.is_some()) {
                    return Err(
                        "birefringent surfaces are not supported in a surface list on the return path".into(),
                    );
                }
                if v.iter()
                    .any(|s| s.before.is_some() || s.after != After::None)
                {
                    return Err(
                        "surfaces with tilts or decenters (before, after) are not supported in a surface list on the return path".into(),
                    );
                }
                // 面の並びは空気中なので、理想レンズも向きを変えずに使える
                if v.iter().any(|s| {
                    (!lensbench_core::elements::reversible(s)
                        && !matches!(
                            s.typ(),
                            SurfType::Paraxial | SurfType::Jones | SurfType::CoordBrk
                        ))
                        || s.grin().is_some()
                }) {
                    return Err(
                        "GRIN and user-defined surfaces are not supported in a surface list on the return path".into(),
                    );
                }
                if !place.on {
                    if place.off == OffMode::Air {
                        let l: f64 = v.iter().map(|s| s.t).sum();
                        self.keep_back(b, l);
                    }
                    return Ok(());
                }
                // 往路の最後の面の厚さ（後の空気）は、復路では最初の面の前の空気
                let tail = v.last().map(|s| s.t).unwrap_or(0.0);
                let len: f64 = v.iter().map(|s| s.t).sum::<f64>() - tail;
                self.gap(tail);
                let before = self
                    .media
                    .get(&self.block_key(b))
                    .cloned()
                    .unwrap_or_default();
                self.back_placed(place, len, &reverse_surfaces(&v, &before)?)?;
            }
            Block::Group {
                blocks,
                place,
                shift,
                ..
            } => {
                if !place.on {
                    return Err("groups that are OFF are not supported on the return path".into());
                }
                // 復路では後の間隔が先: 往路で引いた分を引き、群の後（往路の前の間隔）で足す
                self.gap(-shift);
                let gaps = self.gaps.len();
                let moved = self.back_group_enter(b, place)?;
                for x in blocks.iter().rev() {
                    self.back_block(x)?;
                    self.name_tail_before(gaps, moved);
                    if self.split.stopped {
                        return Ok(());
                    }
                }
                self.back_group_leave(place, moved);
                self.gap(*shift);
            }
            Block::Import {
                source: ImportSource::User(_) | ImportSource::Catalog(_),
                ..
            } => {
                let (g, dir, key) = self.user_group(b)?;
                self.seat_item(b, &g);
                let base = std::mem::replace(&mut self.base, dir);
                self.loading.push(key);
                self.item_at.push(self.item_place(b));
                let start = self.sf.len();
                let r = self.back_block(&g);
                self.item_at.pop();
                self.loading.pop();
                self.base = base;
                r?;
                self.qualify_item(block_id(b), &g, &[[start, self.sf.len()]]);
            }
            Block::Mirror { .. } => return Err("a mirror on the return path".into()),
            Block::Prism { place, .. } => self.prism_back(self.block_key(b), place.on)?,
            Block::Pass { prism, .. } => self.pass_back(self.block_key(b), prism)?,
            Block::Splitter { id, spec, .. } => {
                if spec.has_branches() {
                    return Err(format!(
                        "BS {id}: a BS with branches is never passed backwards (internal error)"
                    )
                    .into());
                }
                self.splitter_back(id)?;
            }
            Block::Detector(_) => return Err("a detector must be the last block".into()),
            Block::Join { splitter, .. } => {
                return Err(format!("join to {splitter}: the way back can't pass a join").into())
            }
            Block::Import {
                source: ImportSource::File(f),
                groups,
                place,
                faces,
                ..
            } => self.back_file(b, f, groups, place, faces.stop)?,
        }
        Ok(())
    }

    /// 復路で、往路に偏心・傾き place・長さ len（光の進む向き）で置いたものを、逆向きの面 rev でたどる
    pub(crate) fn back_placed(
        &mut self,
        place: &Place,
        len: f64,
        rev: &[Surface],
    ) -> lensbench_core::Result<()> {
        if !place.moved() {
            for s in rev {
                self.push(s.clone());
            }
            return Ok(());
        }
        // 往路: CB1（順序 0、d・t）→ 中身（今の座標で l）→ CB2（順序 1、−t・d2、厚さ t2）。復路はその逆:
        // 元の軸で t2 戻る → CB2 の逆（順序 0、−d2・t）→ 逆向きの中身 → CB1 の逆（順序 1、−d・−t）
        let pf = -self.parity;
        let l = len * pf;
        let (dx2, dy2, t2) = cb_return(place, l);
        let [dx, dy] = place.decenter;
        let [tx, ty, tz] = place.tilt;
        // 今の座標で −t2 進む（gap は光の進む向きの長さを取る）
        self.gap(-t2 * self.parity);
        self.put(cb([-dx2, -dy2, tx, ty, tz], 0, 0.0));
        self.mark_placed();
        let start = self.sf.len() - 1;
        for s in rev {
            self.push(s.clone());
        }
        if let Some(s) = self.sf.last_mut() {
            s.t = 0.0;
        }
        self.put(cb([-dx, -dy, -tx, -ty, -tz], 1, 0.0));
        self.mark_ret(place, self.sf.len() - 1 - start, t2, None);
        Ok(())
    }

    /// 展開中のファイル・項目に key があれば、循環の道を並べた誤り
    pub(crate) fn not_loading(&self, key: &Loading) -> lensbench_core::Result<()> {
        let Some(i) = self.loading.iter().position(|l| l == key) else {
            return Ok(());
        };
        let chain: Vec<String> = self.loading[i..]
            .iter()
            .chain([key])
            .map(ToString::to_string)
            .collect();
        Err(format!("a loop of imports: {}", chain.join(" → ")).into())
    }

    /// .zmx・系ファイル・プロジェクトの系を読む。pick はプロジェクトのときの状態と BS の経路
    pub(crate) fn load_zmx(
        &mut self,
        path: &str,
        cfg: usize,
        pick: (Option<&str>, Option<&str>),
    ) -> lensbench_core::Result<System> {
        self.load_file(path, cfg, pick, &BTreeMap::new(), Vec::new())
            .map(|x| x.0)
    }

    /// 状態のピックアップで求めた面の値のうち、取り込み id の中のブロック（道 `id/L2`）のもの。道は中のブロックへ
    /// 直す。当てるのは中身を展開するとき（置き方の戻り・往復を中の決まりで直すため）
    pub(crate) fn picked_inside(&self, id: &str) -> Vec<crate::state_picks::PickedFace> {
        // 品の中の取り込みは、プロジェクトの道では指さない
        if id.is_empty() || self.loading.len() != self.outer {
            return Vec::new();
        }
        (self.project.picked.iter())
            .filter_map(|p| {
                let inner = p.to.block.strip_prefix(id)?.strip_prefix('/')?;
                let mut p = p.clone();
                p.to.block = inner.to_string();
                Some(p)
            })
            .collect()
    }

    /// [`Self::load_zmx`] と、取り込んだのがプロジェクトなら、その展開の面ごとの出どころ（中のブロックの id で面を引く）
    pub(crate) fn load_file(
        &mut self,
        path: &str,
        cfg: usize,
        pick: (Option<&str>, Option<&str>),
        set: &BTreeMap<String, serde_json::Map<String, serde_json::Value>>,
        faces: Vec<crate::state_picks::PickedFace>,
    ) -> lensbench_core::Result<(System, Option<Vec<SurfOrigin>>)> {
        if cfg == 0 {
            return Err(format!("{path}: the configuration number must be 1 or more").into());
        }
        let p = self.base.join(path);
        let picked = pick.0.is_some() || pick.1.is_some() || !set.is_empty() || !faces.is_empty();
        if picked
            && !p
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        {
            return Err(format!("{path}: state, beam_path and set are for a project file").into());
        }
        // 覚えた系（ファイルが変わっていなければ）
        let file = lensbench_core::vfs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        let key = (file.clone(), cfg);
        if let (Some(c), false) = (self.cache, picked) {
            if let Some(mut s) = c.file(&key, &self.env.glass_dirs) {
                self.merge_glasses(&mut s, path)?;
                return Ok((s, None));
            }
        }
        let keep = |me: &Self, s: &System, stamps: Vec<lensbench_core::vfs::PathStamp>| {
            if let Some(c) = me.cache {
                c.insert_file(key, stamps, me.env.glass_dirs.clone(), s.clone());
            }
        };
        // lensbench の系（系ファイル・プロジェクトの .json）も同じように取り込む
        if p.extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        {
            // ファイルは 1 回だけ読む（系ファイルかプロジェクトかは中身で見る）
            let (txt, file_st) = lensbench_core::vfs::read_to_string_stamped(&p)
                .map_err(lensbench_core::Error::io_at(p.display()))?;
            if sysfile::is_system_json(&txt) {
                if picked {
                    return Err(
                        format!("{path}: state, beam_path and set are for a project file").into(),
                    );
                }
                let (res, deps) = lensbench_core::vfs::recording_stamps(|| {
                    lensbench_core::vfs::record_stamps(std::slice::from_ref(&file_st));
                    sysfile::load_text_with(&p, &txt, &self.env.glass_dirs)
                });
                let mut s = res?.0;
                // コンフィグの表を持つ系は、書いたときのコンフィグによらず番号のコンフィグの値に
                if s.configs().is_some() || cfg != 1 {
                    s = s.config(cfg).map_err(|e| format!("{path}: {e}"))?;
                }
                keep(self, &s, deps);
                self.merge_glasses(&mut s, path)?;
                return Ok((s, None));
            }
            if cfg != 1 {
                return Err(format!(
                    "{path}: a project file has only configuration 1 (choose one of its states)"
                )
                .into());
            }
            let me = Loading { file, item: None };
            self.not_loading(&me)?;
            let mut within = self.loading.clone();
            within.push(me);
            // 入れ子のプロジェクトは中のファイルが変わりうるので系は覚えず、中の葉だけ覚える
            let (mut s, inner) = Project::from_json(&txt)
                .and_then(|q| crate::state_picks::with_set(q, pick.0, set))
                .and_then(|mut q| {
                    q.picked = faces;
                    let env = Env::for_file(&p, &self.env.glass_dirs, self.env.catalog);
                    let o = ExpandOpts {
                        state: pick.0,
                        path: pick.1,
                        cache: self.cache,
                        within: &within,
                    };
                    expand(&q, &env, &o)
                        .map(|mut x| {
                            seen_from_outside(&x.system, &mut x.map, &q.blocks);
                            (x.system, x.map)
                        })
                        .map_err(lensbench_core::Error::from)
                })
                .map_err(|e| e.at(p.display()))?;
            self.merge_glasses(&mut s, path)?;
            return Ok((s, Some(inner)));
        }
        let opt = zmx::LoadOptions {
            cfg,
            catalog_dirs: self.env.glass_dirs.clone(),
            ..Default::default()
        };
        let (res, stamps) = lensbench_core::vfs::recording_stamps(|| zmx::load_with(&p, &opt));
        let mut s = res.map_err(|e| format!("{}: {e}", p.display()))?;
        if stamps.iter().any(|st| st.path() == p.as_path()) {
            keep(self, &s, stamps);
        }
        self.merge_glasses(&mut s, path)?;
        Ok((s, None))
    }

    /// 取り込んだ系 s のガラスを表に足す。表に同じ名前で値の違うガラスがあれば（プロジェクトの glass_catalogs と
    /// .zmx の GCAT の別のカタログなど）、s の面は s のガラスのまま: 名前@カタログ の名前で足して面の媒質を
    /// 付け替え、注意を覚える
    pub(crate) fn merge_glasses(
        &mut self,
        s: &mut System,
        from: &str,
    ) -> lensbench_core::Result<()> {
        let mut clash: Vec<String> = s
            .glasses
            .iter()
            .filter(|(k, g)| self.glasses.get(*k).is_some_and(|h| h != *g))
            .map(|(k, _)| k.clone())
            .collect();
        // 表は HashMap なので、注意の順と番号の付け方が実行ごとに変わらないように名前の順に
        clash.sort();
        if clash.is_empty() {
            self.add_glasses(&s.glasses);
            return Ok(());
        }
        let mut own = (*s.glasses).clone();
        let mut renamed = HashMap::new();
        for k in clash {
            let Some(g) = own.remove(&k) else { continue };
            let cat = if g.catalog.is_empty() {
                from
            } else {
                g.catalog.as_str()
            };
            let base = glass::qualified(&k, cat);
            // 同じ値で足してあればその名前、違う値なら番号を付ける
            let mut key = base.clone();
            let mut n = 1;
            while self.glasses.get(&key).is_some_and(|h| *h != g) || own.contains_key(&key) {
                n += 1;
                key = format!("{base}#{n}");
            }
            let theirs = &self.glasses[&k];
            self.notes.push(format!(
                "glass {}: {} uses catalog {}, not {} of glass_catalogs; named {} in this system",
                k,
                from,
                cat,
                if theirs.catalog.is_empty() {
                    "-"
                } else {
                    theirs.catalog.as_str()
                },
                key,
            ));
            own.insert(key.clone(), g);
            renamed.insert(k, key);
        }
        let mut rx = s.clone().into_prescription();
        for d in &mut rx.surfaces {
            if let Material::Glass(m) = &mut d.mat {
                if let Some(k) = renamed.get(m.as_str()) {
                    *m = k.clone();
                }
            }
        }
        rx.glasses = std::sync::Arc::new(own);
        // 名前を変えただけ（屈折率・半直径は同じ）
        *s = rx.build_raw()?;
        self.add_glasses(&s.glasses);
        Ok(())
    }

    /// 無い名前のガラスだけ足す（全部あれば写さない）
    pub(crate) fn add_glasses(&mut self, g: &std::sync::Arc<HashMap<String, Glass>>) {
        if std::sync::Arc::ptr_eq(&self.glasses, g)
            || g.keys().all(|k| self.glasses.contains_key(k))
        {
            return;
        }
        if self.glasses.is_empty() {
            self.glasses = g.clone();
            return;
        }
        let m = std::sync::Arc::make_mut(&mut self.glasses);
        for (k, v) in g.iter() {
            m.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }

    pub(crate) fn lens_element(&mut self, src: &LensSource) -> lensbench_core::Result<Element> {
        match src {
            LensSource::Zmx { zmx, lens, config } => {
                let s = self.load_zmx(zmx, *config, (None, None))?;
                Ok(pick_lens(&s, *lens).map_err(|e| format!("{zmx}: {e}"))?)
            }
            LensSource::Catalog { vendor, part } => {
                let key = (vendor.clone(), part.clone());
                let hit = self
                    .cache
                    .and_then(|c| c.lenses.lock_ok().get(&key).cloned());
                if let Some(h) = hit {
                    self.add_glasses(&h.1);
                    return Ok(h.0.clone());
                }
                let f = self.env.catalog.ok_or_else(|| {
                    format!("lens catalog {vendor} {part}: the catalog can't be read")
                })?;
                // 品が無い（カタログの口の誤り）は符号 catalog.lens_not_found
                // （口が符号を付けていればそのまま）
                let txt = f
                    .zmx(vendor, part)
                    .map_err(|e| match e.code() == e.kind() {
                        true => e.with_code(lensbench_core::error::code::LENS_NOT_FOUND),
                        false => e,
                    })?;
                let raw = zmx::parse_text(&txt)?;
                let s = crate::catalog_system(&raw, &self.env.glass_dirs, None)
                    .map_err(|e| format!("{vendor} {part}: {e}"))?;
                self.add_glasses(&s.glasses);
                // カタログの玉は径が決まっているので半直径は固定（fixed_semi）
                let el = pick_lens(&s, 1).map_err(|e| format!("{vendor} {part}: {e}"))?;
                if let Some(c) = self.cache {
                    let v = std::sync::Arc::new((el.clone(), s.glasses.clone()));
                    c.lenses.lock_ok().insert(key, v);
                }
                Ok(el)
            }
            LensSource::Surfaces { surfaces } => {
                // 面 1 枚の玉は空気の中の面（平面鏡・基準球のような被検物を turn で折り返す。反射は膜から）
                if surfaces.is_empty() {
                    return Err("a lens needs 1 or more surfaces".into());
                }
                let n = surfaces.len();
                let mut v = Vec::new();
                for (i, q) in surfaces.iter().enumerate() {
                    let mut s = surf(q)?;
                    // 玉の中の鏡（裏面鏡・プリズムの反射）は書ける。光が入る面・出る面は鏡にできない
                    if s.is_mirror() && (i == 0 || i + 1 == n) {
                        return Err(format!(
                            "lens surface {}: the first and last surfaces of a lens can't be mirrors",
                            i + 1
                        )
                        .into());
                    }
                    if i + 1 == n {
                        s.t = 0.0;
                        s.mat = Material::Air;
                    } else if is_air(&s.mat) {
                        return Err(format!("lens surface {}: not glass after it", i + 1).into());
                    }
                    v.push(s);
                }
                Ok(Element {
                    kind: Kind::Lens,
                    from: 0,
                    surfaces: v,
                    n: Vec::new(),
                    um: Vec::new(),
                    t: 0.0,
                    reversed: false,
                })
            }
        }
    }

    pub(crate) fn block(
        &mut self,
        b: &Block,
        siblings: &[Block],
        idx: usize,
    ) -> lensbench_core::Result<()> {
        let start = self.sf.len();
        let before = self.before(start);
        self.in_node(b, |c| c.block_inner(b, siblings, idx))?;
        if matches!(b, Block::Import { .. }) {
            self.note_inside(block_id(b), start, before);
        }
        // 鏡は鏡の面だけ（往路を戻る面は除く）。中で覚える
        if !matches!(b, Block::Mirror { .. } | Block::Splitter { .. }) {
            let end = self.turn.left.take().unwrap_or(self.sf.len());
            self.note_own(b, idx, start, end);
        }
        if self.turn.pending {
            self.finish_turn(siblings, idx)?;
        }
        Ok(())
    }

    pub(crate) fn block_inner(
        &mut self,
        b: &Block,
        siblings: &[Block],
        idx: usize,
    ) -> lensbench_core::Result<()> {
        match b {
            Block::Air { id, t, medium } => {
                if let Some(m) = medium {
                    self.fill_gap(m)?;
                }
                self.note_gap(id, *t);
                self.gap(*t)
            }
            Block::Stop {
                semi,
                aperture,
                place,
                ..
            } => {
                let s = Surface {
                    stop: true,
                    semi: *semi,
                    ap: crate::surf_ap(*aperture, *semi),
                    comment: "STOP".into(),
                    ..Default::default()
                };
                self.placed(place, (block_id(b), b.faces()), &mut |c: &mut Self| {
                    c.push(s.clone());
                    Ok(())
                })?;
            }
            Block::Lens {
                source,
                reversed,
                place,
                at: lens_at,
                ..
            } => {
                let mut e = self.lens_element(source)?;
                if *reversed {
                    e = elements::reverse(&e)?;
                }
                // 中身の絞りは使わない（絞りはブロックの stop: i）
                e.surfaces.iter_mut().for_each(|s| s.stop = false);
                if let Some(at) = self.turn_here(b) {
                    if lens_at.is_some() {
                        return Err("turn: a lens placed in global coordinates (at) can't be turned in".into());
                    }
                    let k = at.lens(block_id(b))?;
                    if !place.on {
                        return Err("turn: the block is OFF".into());
                    }
                    // 戻る道で玉の前へ出たら、玉のブロックを覚えてから前のブロックを戻る（[`Ctx::block`]）
                    let start = self.sf.len();
                    let out = self.turn_walk(block_id(b), &e, place, true, k, None)?;
                    self.mark_flip(*reversed, start);
                    if !out {
                        self.turn.pending = true;
                    }
                    return Ok(());
                }
                let rev = *reversed;
                if let Some(a) = lens_at.as_ref().filter(|_| place.on) {
                    self.lens_at(a, place)?;
                }
                self.placed(place, (block_id(b), b.faces()), &mut |c: &mut Self| {
                    let start = c.sf.len();
                    for s in &e.surfaces {
                        if s.is_mirror() {
                            c.push_mirror(s.clone());
                        } else {
                            c.push(s.clone());
                        }
                    }
                    c.mark_flip(rev, start);
                    Ok(())
                })?;
                self.keep_for_return(b);
            }
            Block::Surfaces {
                surfaces, place, ..
            } => {
                let v: Vec<Surface> = surfaces.iter().map(surf).collect::<Result<_, _>>()?;
                if v.iter().any(Surface::is_mirror) {
                    return Err("a surface list can't have a mirror (use a mirror block)".into());
                }
                let v = self.crystal_plates(v)?;
                crate::surface::check_crystal_order(&v)?;
                let m = self.medium();
                self.media.insert(self.block_key(b), m);
                self.placed(place, (block_id(b), b.faces()), &mut |c: &mut Self| {
                    for s in &v {
                        c.push(s.clone());
                    }
                    Ok(())
                })?;
                self.keep_for_return(b);
            }
            Block::Mirror {
                id,
                fold,
                off_axis,
                surface,
                source,
                back,
                at,
                place,
                faces,
            } => {
                if !place.on {
                    return Ok(());
                }
                let start = self.sf.len();
                let back = *back;
                let folded = fold[0] != 0.0 || fold[1] != 0.0;
                if folded && back {
                    return Err(
                        "a mirror that goes back has no fold (tilt the mirror with tilt)".into(),
                    );
                }
                // 光軸が鏡の面と平行になる角（どちらかが ±90°）は反射の向きが決まらない（当たらない光を、桁落ちした座標で
                // 追ってしまう）
                if folded && (fold[0].to_radians().cos() * fold[1].to_radians().cos()).abs() < 1e-9 {
                    return Err(
                        "the fold angle of a mirror makes its face parallel to the optical axis (the angles x and y must not be ±90°)"
                            .into(),
                    );
                }
                let mut m = match source {
                    None => mirror_spec_surface(surface)?,
                    Some(src) => {
                        let (m, item) = self.mirror_from(src, surface)?;
                        crate::mirror_block::same_off_axis(item, *off_axis)?;
                        m
                    }
                };
                if let Some(a) = at {
                    let moved = folded || back || *off_axis != [0.0, 0.0] || place.moved();
                    self.mirror_at(a, m, moved)?;
                    self.note(id, Some(faces), start);
                    return Ok(());
                }
                if *off_axis != [0.0, 0.0] {
                    self.off_axis_mirror(m, *off_axis, folded || back, place)?;
                    self.note(id, Some(faces), start);
                    return Ok(());
                }
                if (folded || place.moved()) && (m.before.is_some() || m.after != After::None) {
                    return Err(
                        "a folded or tilted mirror can't have before or after on its surface"
                            .into(),
                    );
                }
                if folded {
                    self.put(cb([0.0, 0.0, fold[0], fold[1], 0.0], 0, 0.0));
                    self.mark_placed();
                }
                // 取り付けのずれ: 鏡だけを動かし、座標は元へ戻す（復路・反射の光線はずれの分だけ曲がる）
                let ([dx, dy], [tx, ty, tz]) = (place.decenter, place.tilt);
                if place.moved() {
                    self.put(cb([dx, dy, tx, ty, tz], 0, 0.0));
                    self.mark_placed();
                }
                if self.parity < 0.0 {
                    self.flip(&mut m);
                }
                self.put(m);
                self.parity = -self.parity;
                if place.moved() {
                    self.put(cb([-dx, -dy, -tx, -ty, -tz], 1, 0.0));
                    self.mark_placed();
                }
                if folded {
                    // 鏡の後の軸を反射した光軸に乗せる: 前の座標ブレークが R = Rx(tx)·Ry(ty) なら、鏡の座標で入射の軸は
                    // Rᵀz、反射はその z 成分の反転。後の回転 R₂ は R₂z = diag(−1, −1, 1)·Rᵀz を満たせばよく、
                    // R₂ = Ry(ty)·Rx(tx)、つまり同じ角で回す順を逆にした座標ブレーク（順序 1）。1 軸の傾きでは順序によらない
                    self.put(cb([0.0, 0.0, fold[0], fold[1], 0.0], 1, 0.0));
                    self.mark_placed();
                }
                self.note(id, Some(faces), start);
                if back {
                    // 前のブロックを戻る。BS で A 以外の口へ出たら止まり、並びの初めまで戻れば（BS の分岐なら）BS を通る
                    self.go_back(siblings, idx)?;
                    self.split.stopped = false;
                    if self.split.done && idx + 1 < siblings.len() {
                        return Err(
                            "both blocks after a mirror and BS branches (a return path going into a BS branch)".into(),
                        );
                    }
                }
            }
            Block::Import {
                source:
                    ImportSource::File(ImportFile {
                        path,
                        from,
                        to,
                        config,
                        state,
                        beam_path,
                    }),
                groups,
                set,
                reversed,
                place,
                faces,
                ..
            } => {
                if *reversed {
                    return Err(format!(
                        "import {path}: reversed is only for a catalog item (an imported file can't be reversed)"
                    )
                    .into());
                }
                let (s, inner) = self.load_file(
                    path,
                    *config,
                    (state.as_deref(), beam_path.as_deref()),
                    set,
                    self.picked_inside(block_id(b)),
                )?;
                self.zenv.push((
                    path.clone(),
                    s.temperature,
                    s.pressure,
                    s.adjust_index,
                    s.coating_file.clone(),
                ));
                for t in &s.coating_tables {
                    if !self.import_tables.contains(t) {
                        self.import_tables.push(t.clone());
                    }
                }
                // 物体空間・像空間が空気でない .zmx（液浸など）もまるごと取り込む（媒質は物体面・最後の要素が持ち越す）
                let els = elements::split_any(&s);
                // 取り込んだ .zmx の読込の注意（固定したソルブ・読めなかった行など）も展開した系の注意に
                let label = match block_id(b) {
                    "" => path.clone(),
                    id => id.to_string(),
                };
                crate::zmx_links::add_notes(&mut self.notes, &label, &s.import_notes);
                let inst = self.zpicks.len();
                self.zpicks.push(ZmxLinks {
                    path: path.clone(),
                    label,
                    sign: 1.0,
                    pickups: s.pickups.clone(),
                    solves: s.solves.clone(),
                    returns: (s.surfaces.iter().enumerate())
                        .filter_map(|(j, d)| Some((j, d.coord_return?)))
                        .collect(),
                    image: s.image(),
                    obj_comment: s.surfaces[0].comment.clone(),
                    obj_mat: s.surfaces[0].mat.clone(),
                    macro_notes: s.macro_notes.clone(),
                    macro_stops: s.macro_stops(),
                    macros: s.macros.clone(),
                    macro_parms: s.macro_parms.clone(),
                    faces: Vec::new(),
                });
                let (a, z) = (from.unwrap_or(1), to.unwrap_or(s.image() - 1));
                self.zpicks[inst].faces = (a..=z.min(s.image() - 1))
                    .filter(|&j| !s.surfaces[j].is_coord_break())
                    .collect();
                // 範囲の中の要素と、その直後の空気だけを取る（範囲の外の要素の後の空気は除く）
                let mut keep = crate::import_turn::kept(els, a, z);
                // .zmx の絞りは使わない。ブロックの stop: i があれば、その面（.zmx の面番号で引く）を絞りに
                let stop_at = match faces.stop {
                    Some(i) => {
                        let fs = &self.zpicks[inst].faces;
                        Some(*fs.get(i).ok_or_else(|| {
                            format!("stop: surface {i} ({} surfaces in the block)", fs.len())
                        })?)
                    }
                    None => None,
                };
                for e in &mut keep {
                    let from = e.from;
                    for (k, d) in e.surfaces.iter_mut().enumerate() {
                        d.stop = Some(from + k) == stop_at;
                    }
                }
                if let Some(at) = self.turn_here(b) {
                    if !groups.is_empty() {
                        let id = block_id(b);
                        return Err(
                            format!("turn: import {id} has groups, so it can't be turned in").into()
                        );
                    }
                    let t = crate::import_turn::FileTurn::new(&keep, inner).placed(self.parity);
                    return self.turn_file(block_id(b), &t, place, &at, inst);
                }
                let spans = zmx_group_spans(&keep, groups).map_err(|e| format!("{path}: {e}"))?;
                let first = self.sf.len();
                let returns = &s.place_returns.list;
                self.placed(place, (block_id(b), b.faces()), &mut |c: &mut Self| {
                    let sign = c.parity;
                    c.zpicks[inst].sign = sign;
                    let mut i = 0;
                    while i < keep.len() {
                        let Some(&(g, a, z)) = spans.iter().find(|q| q.1 == i) else {
                            c.element_from(&keep[i], sign, Some(inst));
                            i += 1;
                            continue;
                        };
                        let gr = &groups[g];
                        c.element(&Element::air(gr.shift), sign);
                        let start = c.sf.len();
                        c.placed(&gr.place, (&gr.id, Some(&gr.faces)), &mut |c: &mut Self| {
                            for e in &keep[a..=z] {
                                c.element_from(e, sign, Some(inst));
                            }
                            c.carry_returns(returns, inst, sign, start);
                            Ok(())
                        })?;
                        c.note(&gr.id, Some(&gr.faces), start);
                        if gr.shift != 0.0 && c.has_mirror_since(start) {
                            return Err(
                                "a group with a mirror can't be moved (set shift to 0)".into()
                            );
                        }
                        c.element(&Element::air(-gr.shift), sign);
                        i = z + 1;
                    }
                    c.carry_returns(returns, inst, sign, first);
                    let inner = inner.as_deref().filter(|_| !place.on);
                    c.keep_inside(block_id(b), &s, (inst, first, sign), inner);
                    Ok(())
                })?;
                self.keep_for_return(b);
                if let Some(m) = &inner {
                    self.qualify_file(block_id(b), m, inst, first);
                }
            }
            Block::Import {
                id,
                source: src @ (ImportSource::User(_) | ImportSource::Catalog(_)),
                ..
            } => {
                let item = match src {
                    ImportSource::User(UserRef { item, .. }) => item,
                    ImportSource::Catalog(PartRef { part, .. }) => part,
                    ImportSource::File(_) => unreachable!(),
                };
                let (g, dir, key, frame) = self.user_group_frame(b)?;
                self.seat_item(b, &g);
                if let Some(at) = self.turn_here(b) {
                    self.item_turn(block_id(b), &g, &at)?;
                }
                let base = std::mem::replace(&mut self.base, dir);
                self.loading.push(key);
                self.item_at.push(self.item_place(b));
                self.split.item_base = Some(base.clone());
                let start = self.sf.len();
                // 品の群は取り込みのブロックの所に置く: 群の中の玉で光束の turn の戻る道が群の前へ出たら、取り込みの前の
                // ブロック（siblings の idx より前）を戻る。群の範囲（turn.left）と id は取り込みのブロックの展開が覚える
                self.kept.item = Some((id.clone(), b.faces().cloned()));
                let r = self.in_node(&g, |c| c.block_inner(&g, siblings, idx));
                self.kept.item = None;
                self.turn.alias = None;
                self.item_at.pop();
                self.loading.pop();
                self.base = base;
                r?;
                let own = self.own_ranges(idx, start, self.sf.len());
                self.qualify_item(id, &g, &own);
                // 品の枠は、外側の品（項目の中の項目でない）だけ置く
                if let Some((f, rev)) =
                    frame.filter(|_| self.loading.len() == self.outer && self.sf.len() > start)
                {
                    let name = if id.is_empty() {
                        item.clone()
                    } else {
                        id.clone()
                    };
                    // 逆向きの枠は、座がガラスの後ろの面を受ける（置くときにガラスの厚みで前面を決める）
                    let f = if rev { f.flipped() } else { f };
                    self.add_item_frame(name, f, &own);
                }
            }
            Block::Splitter {
                id, spec, place, ..
            } => {
                self.splitter_forward(id, spec, place, siblings, idx)?;
            }
            Block::Prism { id, spec, place, .. } => {
                self.prism_forward(self.block_key(b), id, spec, place)?
            }
            Block::Pass { prism, order, .. } => self.prism_pass(self.block_key(b), prism, order)?,
            Block::Join { splitter, port, .. } => {
                if idx + 1 != siblings.len() {
                    return Err(format!(
                        "join to {splitter}: a join must be the last block of its list"
                    )
                    .into());
                }
                self.join_forward(splitter, port.index())?;
            }
            Block::Detector(d)
                if idx + 1 == siblings.len()
                    && matches!(self.split.levels.last(), Some(Level::Branch { .. })) =>
            {
                self.end_detector = Some(d.clone());
            }
            Block::Detector(_) => {
                return Err(
                    "a detector must be the last block of the project or of a BS port (not inside a group or user catalog)".into(),
                )
            }
            Block::Group {
                blocks,
                place,
                shift,
                ..
            } => {
                let bl = blocks;
                self.gap(*shift);
                let start = self.sf.len();
                let level = self.group_level(bl, (place, *shift), siblings, idx);
                self.split.levels.push(level);
                let r = self.placed(place, (block_id(b), b.faces()), &mut |c: &mut Self| {
                    for (i, x) in bl.iter().enumerate() {
                        // 光束の turn の戻る道が群の前へ出たら、折り返した玉の後ろのブロックはたどらない
                        if c.split.done || c.turn.exit {
                            break;
                        }
                        c.block(x, bl, i)?;
                    }
                    Ok(())
                });
                self.split.levels.pop();
                r?;
                if self.turn.exit {
                    // 光束の turn の戻る道が群の前へ出た: 群の置き方・移動を戻し、群の前のブロックを戻る
                    self.turn.exit = false;
                    if place.moved() {
                        let [dx, dy] = place.decenter;
                        let [tx, ty, tz] = place.tilt;
                        self.put(cb([-dx, -dy, -tx, -ty, -tz], 1, 0.0));
                        self.mark_placed();
                        // 戻る道の面（外の群の復路の範囲がここで切れない）
                        if let Some(o) = self.map.last_mut() {
                            o.back = true;
                        }
                    }
                    self.gap(*shift);
                    // 群の範囲はここまで（この後は群の前のブロックの戻りの面）
                    let end = self.sf.len();
                    let r = self.finish_turn(siblings, idx);
                    self.turn.left = Some(end);
                    return r;
                }
                if *shift != 0.0 && self.has_mirror_since(start) {
                    return Err("a group with a mirror can't be moved (set shift to 0)".into());
                }
                self.note_group_ret(b, place);
                self.gap(-shift);
            }
        }
        Ok(())
    }
}
