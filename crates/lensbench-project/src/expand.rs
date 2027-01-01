//! 展開の入口（状態・経路）と、面の並びのあとの仕上げ（機構部品の配置・面の操作と編集・群の移動・ピックアップの保持）

use super::*;
use crate::mech_source::{mech_spec, MechFound};
use crate::zmx_links::ZmxLinks;
use lensbench_core::error::code;
use lensbench_core::glass::DIRS_HINT as HINT;
use std::collections::BTreeSet;
/// .zmx の取り込みの群の、要素の範囲 (群の番号, 最初, 最後)。最初・最後は面が from〜to に始まる要素（空気でない）
pub(crate) fn zmx_group_spans(
    keep: &[Element],
    groups: &[ZmxGroup],
) -> lensbench_core::Result<Vec<(usize, usize, usize)>> {
    let mut out: Vec<(usize, usize, usize)> = Vec::new();
    for (g, gr) in groups.iter().enumerate() {
        let label = if gr.id.is_empty() { &gr.name } else { &gr.id };
        if gr.from > gr.to {
            return Err(format!(
                "group {label}: surfaces {} to {} are in reverse order",
                gr.from, gr.to
            )
            .into());
        }
        let inside: Vec<usize> = (0..keep.len())
            .filter(|&i| keep[i].kind != Kind::Air && (gr.from..=gr.to).contains(&keep[i].from))
            .collect();
        let (Some(&a), Some(&z)) = (inside.first(), inside.last()) else {
            return Err(format!(
                "group {label}: no imported lenses or surfaces in surfaces {} to {}",
                gr.from, gr.to
            )
            .into());
        };
        if let Some(o) = out.iter().find(|o| a <= o.2 && o.1 <= z) {
            return Err(format!("group {label} overlaps group {}", groups[o.0].name).into());
        }
        out.push((g, a, z));
    }
    Ok(out)
}

#[doc(hidden)]
pub fn surf(q: &SurfSpec) -> lensbench_core::Result<Surface> {
    if q.stop || q.object || q.image {
        return Err(
            "a surface of a block can't have stop, object or image (use stop of the block)".into(),
        );
    }
    crate::sysfile_v2::read::surface(q.to_row()?).map_err(Into::into)
}

pub(crate) fn pick_lens(s: &System, k: usize) -> lensbench_core::Result<Element> {
    let els = elements::split(s)?;
    let lenses: Vec<&Element> = els.iter().filter(|e| e.kind == Kind::Lens).collect();
    match lenses.get(k.wrapping_sub(1)) {
        Some(e) => Ok((*e).clone()),
        None => Err(lensbench_core::Error::Invalid(format!(
            "no lens {k} ({} lenses)",
            lenses.len()
        ))),
    }
}

/// 展開の選び方（[`expand`]）
#[derive(Clone, Copy, Default)]
pub struct ExpandOpts<'a> {
    /// 状態（None なら変更なし）
    pub state: Option<&'a str>,
    /// ビームスプリッターの経路（BS を通る順の T・R）。None なら状態・プロジェクトの path
    pub path: Option<&'a str>,
    /// カタログの玉を使い回す（同じ環境の展開の間だけで共有する）
    pub cache: Option<&'a SourceCache>,
    /// 外側で展開中のファイル・項目（取り込んだプロジェクトを展開するとき、循環を見つける）。ふつうは空
    pub within: &'a [Loading],
}

/// 展開中のファイル（正規化したパス）と、ユーザーカタログならその項目
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loading {
    pub file: PathBuf,
    pub item: Option<String>,
}

impl std::fmt::Display for Loading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.item {
            Some(it) => write!(f, "{} item {it}", self.file.display()),
            None => write!(f, "{}", self.file.display()),
        }
    }
}

/// 展開の結果
#[derive(Debug, Clone)]
pub struct Expansion {
    /// 順次の面の列の系
    pub system: System,
    /// 展開で落としたもの（取り込んだ範囲の外を参照するピックアップなど）の注意
    pub notes: Vec<Note>,
    /// id のある空気のブロックが入る面（差し替え探索の間隔の変数、[`Gap`]）
    pub gaps: Vec<Gap>,
    /// 系の面ごとの出どころ（`system.surfaces` と同じ長さ。物体面・像面は既定値）
    pub map: Vec<SurfOrigin>,
    /// 往復でたどった同じ面を最初のたどりへつないだピックアップ（`system.pickups` の中の、展開が足したもの）
    pub linked: Vec<lensbench_core::pickup::Pickup>,
    /// 像面に置いた検出器のブロック（プロジェクトの最後のブロックか、経路が終わる BS の口の先の並びの最後）
    pub detector: Option<crate::DetectorBlock>,
}

/// 展開した系の面 1 つの出どころ（[`Expansion::map`]）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SurfOrigin {
    /// 面を足した id のあるブロック・群（内から外へ。.zmx の取り込みの群も）
    pub blocks: Vec<String>,
    /// 合流（`join`）で途中から入った群（面の番号が群の初めからと合わないので、`blocks` には入れない）
    pub(crate) joined: Vec<String>,
    /// 鏡の `back` で復路にたどった面
    pub back: bool,
    /// 裏返して置いた玉（`reversed`）の面なら、その玉の番号（1 始まり、展開の中で数える）
    pub flip: Option<usize>,
    /// 枠付きのユーザーカタログの品の面なら、その品の番号（[`Ctx::frames`]）
    pub(crate) frame: Option<usize>,
    /// .zmx の取り込みの番号と、元の .zmx の面番号（ピックアップを付け替える）
    pub(crate) zmx: Option<(usize, usize)>,
    /// 面を足した、面の上書き・操作を持つブロック・群（[`Ctx::sites`] の番号）
    pub(crate) mods: Vec<usize>,
    /// 面を足したプロジェクトの木のいちばん内のブロックと、その中の何番目の面か（[`FaceId`]。物体面・像面は None）。
    /// 状態・経路の違う展開の間で同じ面を探す（[`Expansion::find_face`]）
    pub face: Option<FaceId>,
    /// 展開中だけ: 面を足した木のブロックのアドレス（[`Ctx::leaf`]）。展開の終わりに face にして 0 に戻す
    pub(crate) leaf: usize,
    /// ブロックの偏心・傾き（置き方）の入口・戻りの座標ブレーク（ブロックの面ではない。surface_edits の coordbrk の
    /// 番号に数えない）
    pub(crate) placed: bool,
    /// 置き方の戻りの座標ブレークなら、置いたときの値（面の上書きの後に置き直す、[`replace_ret`]）
    pub(crate) ret: Option<PlacedRet>,
    /// 面の上書きが書く番号・厚さとの違い（[`EditShift`]）
    pub(crate) edit: EditShift,
    /// インポートの最初・最後の面なら、そのブロックの id と、インポートの中にある前・後ろの長さ [mm]（[`BlockSpans::inside`]）
    pub(crate) head: Option<(String, f64)>,
    pub(crate) tail: Option<(String, f64)>,
    /// 光束の `turn` で折り返しながらたどった玉の面なら、玉の面の番号（座標ブレークを除いて 0 から）と玉の面の数。
    /// 範囲が玉の途中から始まる・終わるので、ブロックの面はこの番号で引く
    pub(crate) part: Option<(usize, usize)>,
    /// BS の面なら、どの BS を通ったどの面か（[`crate::splitter::BsAt`]）
    pub(crate) bs: Option<crate::splitter::BsAt>,
    /// 順次の面だけでは閉じない立体（プリズム）の面なら、その立体の本当の形（場面で面を切り、立体を閉じる）。同じプリズムの面は
    /// どの回（`back`・`pass`）も同じ `Arc`
    pub outline: Option<std::sync::Arc<crate::solid::Outline>>,
}

/// プロジェクトのブロックの木の中の位置（上から順の段）
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodePath(pub Vec<NodeStep>);

/// [`NodePath`] の段
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NodeStep {
    /// 並び（最上位・群の中）の i 番目のブロック
    Block(usize),
    /// BS の腕（0 透過 t・1 反射 r・2 d）の i 番目のブロック
    Arm(u8, usize),
}

/// 展開した系の面の、プロジェクトの中での名前（[`SurfOrigin::face`]）。ブロックの木が同じなら、状態・BS の経路が違う
/// 展開でも同じ面は同じ名前になる
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FaceId {
    /// 面を足したいちばん内のブロック（ユーザーカタログの品は品のブロック、BS の腕の中は BS）
    pub node: NodePath,
    /// 鏡の `back` で復路にたどった面
    pub back: bool,
    /// そのブロックを同じ向きで何回目にたどった範囲か（0 始まり）
    pub pass: usize,
    /// 座標ブレーク（偏心・傾き・折り曲げの座標の面）か
    pub cb: bool,
    /// 偏心・傾けた置き方の戻りの座標ブレークか（往路では、後ろの空気の厚さを持つ）
    pub ret: bool,
    /// 戻りのある偏心・傾けた置き方の入口の座標ブレークか（往路では、置いた群の頭の空気の厚さを持つ）
    pub enter: bool,
    /// 範囲の中の番号（0 始まり、たどった順）。座標ブレークとほかの面は別に数える（偏心の有無が状態で変わっても、
    /// ほかの面の番号はずれない）
    pub index: usize,
}

/// ブロックの木のブロック（アドレス）ごとの位置
pub(crate) fn node_paths(blocks: &[Block]) -> HashMap<usize, NodePath> {
    fn walk(
        v: &[Block],
        pre: &mut Vec<NodeStep>,
        arm: Option<u8>,
        out: &mut HashMap<usize, NodePath>,
    ) {
        for (i, b) in v.iter().enumerate() {
            pre.push(match arm {
                Some(a) => NodeStep::Arm(a, i),
                None => NodeStep::Block(i),
            });
            out.insert(b as *const Block as usize, NodePath(pre.clone()));
            match b {
                Block::Group { blocks, .. } => walk(blocks, pre, None, out),
                Block::Splitter { spec, .. } => {
                    for (a, l) in [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                        .into_iter()
                        .enumerate()
                    {
                        walk(l, pre, Some(a as u8), out);
                    }
                }
                _ => {}
            }
            pre.pop();
        }
    }
    let mut out = HashMap::new();
    walk(blocks, &mut Vec::new(), None, &mut out);
    out
}

impl Expansion {
    /// 面の名前が id の面（[`SurfOrigin::face`]）。無ければ None
    pub fn find_face(&self, id: &FaceId) -> Option<usize> {
        self.map.iter().position(|o| o.face.as_ref() == Some(id))
    }
}

impl SurfOrigin {
    /// 面が id のブロック・群のものか
    pub fn is_in(&self, id: &str) -> bool {
        self.blocks.iter().any(|b| b == id)
    }
}

/// id のあるブロック・群 1 つの系の面の範囲（[`Expansion::block_spans`]）
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct BlockSpans {
    pub id: String,
    /// 往路の範囲（系の面の番号 [最初, 最後]、たどった順）
    pub forward: Vec<[usize; 2]>,
    /// 鏡の `back` で復路にたどった範囲
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub back: Vec<[usize; 2]>,
    /// 光束の `turn` で折り返しながらたどった玉の面: (系の面, 玉の面の番号)
    #[serde(rename = "turned", skip_serializing_if = "Vec::is_empty")]
    pub(crate) parts: Vec<(usize, usize)>,
    /// インポートの中にある前後の長さ
    #[serde(flatten)]
    pub inside: crate::Inside,
}

/// id のあるブロック・群（BS・開口・絞り・群も。面を足さない空気は出ない）ごとの系の面の範囲。並びは最初の面の順
pub fn block_spans(map: &[SurfOrigin]) -> Vec<BlockSpans> {
    let mut ids: Vec<&str> = Vec::new();
    for o in map {
        // 内から外への並びを、外（群）が先に出るように逆にたどる
        for b in o.blocks.iter().rev() {
            if !ids.contains(&b.as_str()) {
                ids.push(b);
            }
        }
    }
    ids.into_iter()
        .map(|id| BlockSpans {
            id: id.to_string(),
            forward: block_runs(map, id, Some(false)),
            back: block_runs(map, id, Some(true)),
            parts: crate::turn::parts(map, id),
            inside: crate::groups::inside_of(map, id),
        })
        .collect()
}

impl Expansion {
    /// [`block_spans`]
    pub fn block_spans(&self) -> Vec<BlockSpans> {
        block_spans(&self.map)
    }
}

/// id のブロック・群の面の範囲（系の面の番号 [最初, 最後]）。続けて同じ向きにたどった範囲ごとに、たどった順。
/// back が Some なら往路（false）か復路（true）の範囲だけ
pub fn block_runs(map: &[SurfOrigin], id: &str, back: Option<bool>) -> Vec<[usize; 2]> {
    if id.is_empty() {
        return Vec::new();
    }
    runs_where(map, |o| o.is_in(id), back)
}

/// [`block_runs`] と同じ。面が入るかを f で決める
pub(crate) fn runs_where(
    map: &[SurfOrigin],
    f: impl Fn(&SurfOrigin) -> bool,
    back: Option<bool>,
) -> Vec<[usize; 2]> {
    let mut out: Vec<[usize; 2]> = Vec::new();
    let mut prev: Option<(usize, bool)> = None;
    for (j, o) in map.iter().enumerate() {
        if !f(o) {
            prev = None;
            continue;
        }
        match (prev, out.last_mut()) {
            (Some((pj, pb)), Some(r)) if pj + 1 == j && pb == o.back => r[1] = j,
            _ => out.push([j, j]),
        }
        prev = Some((j, o.back));
    }
    out.retain(|r| back.is_none_or(|b| map[r[0]].back == b));
    out
}

/// id のブロック・群の往路の最初の範囲
pub(crate) fn fwd_run(map: &[SurfOrigin], id: &str) -> Option<[usize; 2]> {
    block_runs(map, id, Some(false)).into_iter().next()
}

/// id のある空気のブロックが入る面: (id, 面番号, 向き, 空気の厚さ)。向きは鏡の後（光が −z へ進む）で −1（面の厚さは −t）。
/// 往復で 2 回通る空気は 2 つ並ぶ。面の厚さには、同じ面に入る他の空気・群の移動も足されている
pub type Gap = (String, usize, f64, f64);

/// プロジェクトを順次の面の列の系に展開する。誤りはブロックの中で起きたらその位置を持つ（[`ExpandError`]。
/// `?` で [`lensbench_core::Error`] に直すとブロックの名前が文の前に付く）
pub fn expand(p: &Project, env: &Env, o: &ExpandOpts) -> Result<Expansion, ExpandError> {
    let with;
    let p = match o.state {
        Some(n) => {
            with = p.with_state_and_path(n, o.path.is_some())?;
            &with
        }
        None => p,
    };
    // 状態のピックアップの面の値は、求めてから面の上書きと同じ所で当てる
    let p = &*crate::state_picks::resolve_face_picks(p, env, o)?;
    match expand_inner(
        p,
        env,
        o.path.or(p.path.as_deref()),
        false,
        o.cache,
        o.within,
    )? {
        Walk::Done(x) => Ok(*x),
        _ => Err(lensbench_core::Error::from(
            "internal error: the BS path is short outside the path search",
        )
        .into()),
    }
}

/// BS の id を集める（重なりを調べる）
pub(crate) fn splitter_ids<'x>(v: &'x [Block], out: &mut Vec<&'x str>) {
    for b in v {
        match b {
            Block::Splitter { id, spec, .. } => {
                out.push(id);
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    splitter_ids(l, out);
                }
            }
            Block::Group { blocks, .. } => splitter_ids(blocks, out),
            _ => {}
        }
    }
}

/// 展開の行き着いた先
pub(crate) enum Walk {
    /// 経路の文字が足りない（経路を探すときだけ）
    Need,
    /// 経路を探すとき: 輪の周回が多すぎる（[`crate::splitter::RING_TRIPS`]）か、光束の折り返しを通らない（一覧に入れない）
    Over,
    /// 経路を探すとき: ブロックを終わりまでたどれた（系は組まない）
    Walked,
    Done(Box<Expansion>),
}

/// 展開の本体。search（経路を探す）なら、経路の文字が足りなければ [`Walk::Need`]、ブロックを終わりまで
/// たどれたら系を組まずに [`Walk::Walked`]
pub(crate) fn expand_inner(
    p: &Project,
    env: &Env,
    path: Option<&str>,
    search: bool,
    cache: Option<&SourceCache>,
    within: &[Loading],
) -> Result<Walk, ExpandError> {
    splitter::expand_mode(p, env, path, search, cache, within, splitter::Mode::Normal)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn expand_body(
    p: &Project,
    env: &Env,
    path: Option<&str>,
    search: bool,
    cache: Option<&SourceCache>,
    within: &[Loading],
    failed: &mut Option<NodePath>,
    mode: splitter::Mode,
    placed_items: Vec<crate::part_source::PlacedItem>,
) -> lensbench_core::Result<Walk> {
    {
        let mut ids = Vec::new();
        splitter_ids(&p.blocks, &mut ids);
        if ids.iter().any(|id| id.is_empty()) {
            return Err("a BS (splitter) needs an id".into());
        }
        // 重なり・禁則の文字は、GUI・Python が組んだプロジェクト（読込を通らない）もここで止める
        crate::ids::check_ids(&p.blocks)?;
    }
    if p.wavelengths.is_empty() {
        return Err("no wavelengths".into());
    }
    if p.primary == 0 || p.primary > p.wavelengths.len() {
        return Err(format!(
            "primary wavelength {} (there are {} wavelengths)",
            p.primary,
            p.wavelengths.len()
        )
        .into());
    }
    let mut dirs = env.glass_dirs.clone();
    crate::model::zmx_dirs(&p.blocks, &env.base, &mut dirs);
    let dirs = glass::catalog_dirs(&dirs);
    let (glasses, missing) = glass::load_catalogs_shared(&p.glass_catalogs, &dirs);
    if !missing.is_empty() {
        return Err(lensbench_core::Error::Invalid(format!(
            "glass catalog not found: {}. Pass catalog folders with --glass-dir (CLI), glass_dirs (serve, Python) or LENSBENCH_GLASSCAT",
            missing.join(", ")
        ))
        .with_code(code::GLASS_NOT_FOUND));
    }
    // 面の上書き・操作を持つブロックに番号を付けた写し（無ければそのまま）
    let keyed;
    let p = match number_sites(p) {
        Some(q) => {
            keyed = q;
            &keyed
        }
        None => p,
    };
    let mut sites = Vec::new();
    face_sites(&p.blocks, &mut sites);
    let mut c = Ctx {
        env,
        project: p,
        axis_wave: crate::prism::axis_wave(p),
        cache,
        base: env.base.clone(),
        loading: within.to_vec(),
        item_at: Vec::new(),
        outer: within.len(),
        sf: Vec::new(),
        map: Vec::new(),
        noted: Vec::new(),
        nflip: 0,
        moved_in: 0,
        flip_err: None,
        zpicks: Vec::new(),
        lead: 0.0,
        parity: 1.0,
        glasses,
        coats: HashMap::new(),
        nstop: 0,
        gaps: Vec::new(),
        auto_airs: crate::auto_air::names(&p.blocks),
        kept: Default::default(),
        split: mode.split_state(path, search)?,
        turn: TurnState::new(p),
        media: HashMap::new(),
        inside: HashMap::new(),
        prisms: Default::default(),
        group_ret: HashMap::new(),
        frames: Vec::new(),
        zenv: Vec::new(),
        placed_items,
        import_tables: Vec::new(),
        nodes: node_paths(&p.blocks),
        leaf: Vec::new(),
        failed: None,
        notes: Vec::new(),
        end_detector: None,
    };
    for (i, b) in p.blocks.iter().enumerate() {
        if c.split.done {
            break;
        }
        // 検出器（最後のブロック）は面を足さない。像面に置く
        if let Block::Detector(d) = b {
            if i + 1 == p.blocks.len() {
                c.end_detector = Some(d.clone());
                continue;
            }
        }
        match c.block(b, &p.blocks, i) {
            // 経路の文字が足りない（経路を探すとき。paths が次の文字を試す）
            Err(_) if c.split.need => return Ok(Walk::Need),
            Err(_) if c.split.over => return Ok(Walk::Over),
            Err(e) => {
                *failed = c.failed.take();
                return Err(e);
            }
            Ok(()) => {}
        }
        if let Some(e) = c.flip_err.take() {
            return Err(e);
        }
    }
    if let Some(e) = c.turn.left_over() {
        // 経路を探すとき、光束の折り返しが 1 つも無い経路（折り返す玉が BS のほかの腕）は光束の経路でない
        if search && c.turn.count() == 0 {
            return Ok(Walk::Over);
        }
        return Err(e.into());
    }
    // 像面の検出器: 最上位の並びの最後まで進んだか、BS の口の先の並びの最後の検出器で経路が終わった。折り返しで
    // 戻って終わる経路・検出器の無い口で終わる経路には無い
    let detector = c.end_detector.take();
    if c.split.pos < c.split.path.len() {
        return Err(format!(
            "path {}: too many letters (the BS is passed {} times)",
            path.unwrap_or(""),
            c.split.pos
        )
        .into());
    }
    // ブロックの stop: i があれば、絞りのブロックは無くてよい（あれば絞りは stop: i の面に移る。数は面に置いた後に確かめる）
    let stop_op = sites.iter().any(|(_, f, _)| f.stop.is_some());
    if c.nstop != 1 && !stop_op {
        return Err(format!("{} stops (exactly one is needed)", c.nstop).into());
    }
    if search {
        return Ok(Walk::Walked);
    }
    if c.nstop == 0 && !c.sf.iter().any(|f| f.stop) {
        // 仮の絞り（ブロックの stop で移す。取り込みの stop: i は展開が中身の面に置いてある）
        if let Some(f) = c.sf.first_mut() {
            f.stop = true;
        }
    }
    let wl: Vec<f64> = p.wavelengths.iter().map(|w| w.um).collect();
    let wt: Vec<f64> = p.wavelengths.iter().map(|w| w.weight).collect();
    let mut obj = crate::zmx_links::object_surface(p.object.as_deref())?;
    obj.t = p.object_distance.unwrap_or(f64::INFINITY);
    let mut sf = vec![obj];
    if p.object_distance.is_some() {
        sf[0].t += c.lead;
    }
    if c.sf.len() != c.map.len() {
        // 面は put か element_from で足す（出どころの表を面と揃える）
        return Err(format!(
            "internal error: {} surfaces but {} sources",
            c.sf.len(),
            c.map.len()
        )
        .into());
    }
    sf.append(&mut c.sf);
    let org: Vec<Option<(usize, usize)>> = c.map.iter().map(|o| o.zmx).collect();
    // 系の面ごとの出どころ（物体面・像面はブロックの外）
    let mut map = vec![SurfOrigin::default()];
    map.append(&mut c.map);
    map.push(SurfOrigin::default());
    let zpicks = std::mem::take(&mut c.zpicks);
    sf.push(match &p.image {
        // 書いていない像面は平面で、半直径は自動（面の行の半直径の省略と同じ）
        None => Surface {
            semi_auto: true,
            ..Surface::default()
        },
        Some(r) => {
            if r.stop
                || r.object
                || r.t != 0.0
                || r.medium.is_some()
                || r.coordinate_break.is_some()
            {
                return Err(
                    "image: stop, object, t, medium and coordinate_break can't be written".into(),
                );
            }
            let mut r = (**r).clone();
            r.image = false;
            crate::sysfile_v2::read::surface(r).map_err(|e| format!("image: {e}"))?
        }
    });
    crate::faces::name_faces(&mut map, &sf, &c.nodes);
    crate::replace_ret::air_after_blocks(&sf, &mut map);
    // 面の後の媒質が決まるか（屈折率は系を作るときに解く。GRIN の面の材料名は分布の名前でガラスではない）
    let envr = p.environment;
    // 名前@カタログ のガラス（同じ名前の別のガラスと分けた名前）は、そのカタログから引く
    let named: Vec<String> = sf
        .iter()
        .filter_map(|d| {
            d.mat
                .glass()
                .filter(|g| g.contains('@'))
                .map(str::to_string)
        })
        .filter(|g| !c.glasses.contains_key(g))
        .collect();
    if !named.is_empty() {
        let t = std::sync::Arc::make_mut(&mut c.glasses);
        glass::resolve_qualified(t, named.iter().map(String::as_str), &dirs);
    }
    for (j, d) in sf.iter_mut().enumerate() {
        let known = (j > 0 && (d.is_mirror() || d.is_coord_break()))
            || is_air(&d.mat)
            || d.mat.glass().is_some_and(|g| c.glasses.contains_key(g))
            || matches!(d.mat, Material::Index(_) | Material::Model { .. })
            || d.grin().is_some();
        if !known {
            return Err(glass_missing(j, &d.mat.name()));
        }
        // 複屈折材の板の入口: 異常光の屈折率
        if let Some(lensbench_core::surface::Bire::In { ne, .. }) = d.bire.as_mut() {
            let en = lensbench_core::surface::Bire::e_name(&d.mat.name());
            let g = c.glasses.get(&en).ok_or_else(|| {
                format!(
                    "surface {j}: extraordinary glass {en} of birefringent material {} is not in the catalogs",
                    d.mat
                )
            })?;
            *ne = wl
                .iter()
                .map(|&l| g.index(l, envr.temperature_c, envr.pressure_atm, envr.adjust_index))
                .collect();
        }
        // 複屈折材の波長板: 板のガラスを引き、設計波長の行列を作り直す
        if let Some(r) = d.retarder.as_mut().filter(|r| !r.plates.is_empty()) {
            r.resolve(&c.glasses)
                .map_err(|e| format!("surface {j}: {e}"))?;
            let m = r.jones8(r.wl0);
            if let Some(j) = d.jones_mut() {
                *j = m;
            }
        }
        // 屈折面での反射（ビームスプリッター）: 反対側の媒質の屈折率
        if let Some(r) = &mut d.reflect {
            r.n = if is_air_name(&r.mat) {
                vec![1.0; wl.len()]
            } else if let Some(g) = c.glasses.get(r.mat.trim()) {
                wl.iter()
                    .map(|&l| g.index(l, envr.temperature_c, envr.pressure_atm, envr.adjust_index))
                    .collect()
            } else if matches!(
                Material::parse(&r.mat),
                Material::Index(_) | Material::Model { .. }
            ) {
                Vec::new() // 光束の turn の反対側の媒質（組んだ後で入れる）
            } else {
                return Err(format!("surface {j}: glass {} is not in the catalogs", r.mat).into());
            };
        }
    }
    // 条件で定める視野の面の名前は展開した後で引く
    let ft = p.fields.kind.plain().unwrap_or(FieldType::Angle);
    if p.fields.vignetting.len() > p.fields.points.len() {
        return Err(format!(
            "fields: {} vignetting rows for {} fields",
            p.fields.vignetting.len(),
            p.fields.points.len()
        )
        .into());
    }
    let fields: Vec<Field> = p
        .fields
        .points
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let mut f = Field::xy(q[0], q[1]);
            f.w = p.fields.weights.get(i).copied().unwrap_or(1.0);
            if let Some(&[vdx, vdy, vcx, vcy, van]) = p.fields.vignetting.get(i) {
                (f.vdx, f.vdy, f.vcx, f.vcy, f.van) = (vdx, vdy, vcx, vcy, van);
            }
            f
        })
        .collect();
    let mut s = System::new(
        sf,
        wl,
        wt,
        p.primary - 1,
        fields,
        ft,
        p.fields.norm,
        (p.aperture.kind, p.aperture.value),
        p.telecentric,
        p.aiming,
        c.glasses,
    )?
    .into_prescription();
    s.name = p.name.clone();
    // プロジェクトのマクロは系のマクロの先頭（ソルブの番号がそのまま。取り込んだ .zmx のマクロはその後ろに足す）
    s.macros = crate::zmx_links::project_macros(&p.macros)?;
    // 同梱のカタログ（屈折率だけ）から取ったガラスを知らせる
    let b = glass::builtin::note_for(&s, &p.glass_catalogs, &dirs);
    s.import_notes.extend(b);
    s.import_notes.extend(std::mem::take(&mut c.notes));
    s.temperature = envr.temperature_c;
    s.pressure = envr.pressure_atm;
    s.adjust_index = envr.adjust_index;
    s.floating_clip = p.floating_clip;
    s.mech_clip = p.mech_clip;
    s.apodization = p.apodization;
    s.ropd = p.ropd;
    (s.aim_pupil, s.input_pol, s.glass_template) = (p.aim_pupil, p.input_pol, p.glass_template);
    if let Some(v) = p.vig_interp {
        s.vig_interp = v;
    }
    s.projection = p.projection.clone();
    // 膜: プロジェクトの coatings はカタログの同じ名前より優先
    s.coat_tables = c.coats;
    for (k, spec) in &p.coatings {
        let t = spec.table().map_err(|e| format!("coating {k}: {e}"))?;
        s.coat_tables.insert(k.clone(), t);
    }
    if p.afocal {
        s.afocal = true;
        s.afocal_unit = p.afocal_unit;
    }
    if p.fields.kind == FieldKind::Solve && p.fields.solve.is_none() {
        return Err("when the fields type is solve, write the condition in solve".into());
    } else if p.fields.kind != FieldKind::Solve && p.fields.solve.is_some() {
        return Err("fields solve only with type solve".into());
    }
    let mut s = s.build_raw()?;
    // 視野の条件の面はブロックの面で書くので、展開した系の面の番号は系を作ってから引く
    if let (FieldKind::Solve, Some(c)) = (p.fields.kind, &p.fields.solve) {
        let f = |r: &SurfAt| -> lensbench_core::Result<usize> {
            surf_at_index(&s, &map, r)
                .map_err(|e| e.map_message(|e| format!("field condition: {e}")))?
                .ok_or_else(|| format!("field condition: no surface {}", r.text()).into())
        };
        let cond = match c {
            FieldSolveSpec::Position { surface } => FieldCond::Position { surf: f(surface)? },
            FieldSolveSpec::DirSum { s1, s2 } => FieldCond::DirSum {
                s1: f(s1)?,
                s2: f(s2)?,
            },
            FieldSolveSpec::DirDiff { s1, s2 } => FieldCond::DirDiff {
                s1: f(s1)?,
                s2: f(s2)?,
            },
        };
        s.edit_raw(|rx| {
            rx.field_type = FieldType::Solve(cond);
            Ok(())
        })?;
    }
    fill_turned(&mut s, &c.turn.turned)?;
    let (picks, medium) = keep_pickups(&mut s, &org, &zpicks)?;
    let mut warn = Note::all(NoteKind::Pickup, None, picks);
    warn.extend(Note::all(NoteKind::Medium, None, medium));
    for (path, t, pr, adj, _) in &c.zenv {
        let e = &p.environment;
        // どちらも補正しないなら温度・気圧は屈折率に効かない
        if !*adj && !e.adjust_index {
            continue;
        }
        // 屈折率の補正は 20 °C・1 atm の外でだけ効く
        let off_ref = e.temperature_c != 20.0 || e.pressure_atm != 1.0;
        if (t - e.temperature_c).abs() > 1e-9
            || (pr - e.pressure_atm).abs() > 1e-9
            || (off_ref && *adj != e.adjust_index)
        {
            warn.push(Note::new(NoteKind::Environment, None, format!(
                "{path}: the .zmx environment ({t} °C, {pr} atm) differs from the project environment ({} °C, {} atm); indices are computed in the project environment (change it with environment)",
                e.temperature_c, e.pressure_atm
            )));
        }
    }
    // 玉・群のパラメータ: 玉モードの玉 lens1 … と、id のあるブロック・群（同じ id の範囲は 1 つの玉・群）
    let mut rx = s.prescription().clone();
    rx.units = s.lens_units();
    crate::twins::join_lenses(&mut rx.units, &map);
    // 取り込んだ .zmx の膜ファイル（面の膜の名前はそのファイルで引く）。違うファイルの .zmx が 2 つ以上なら最初のもの
    crate::zmx_links::carry_notes(&mut rx, &zpicks);
    crate::zmx_links::coating_file(
        &mut rx,
        &c.zenv,
        p.coating_file.as_deref(),
        &c.placed_items,
        &env.base,
        &env.glass_dirs,
        &mut warn,
    );
    // 膜の実測表: 取り込んだプロジェクト・系ファイルのもの、その後にプロジェクトのもの（後のものが勝つ）
    rx.coating_tables = c.import_tables.clone();
    // 系に入れるパスは絶対に（系ファイルに書くときに書く先のフォルダからの相対にする、sysfile::save）
    rx.coating_tables.extend(p.coating_tables.iter().map(|f| {
        let f = env.base.join(f);
        std::path::absolute(&f).unwrap_or(f)
    }));
    let mut s = rx.build_raw()?;
    for id in &c.noted {
        let id = id.as_str();
        let mut spans = block_runs(&map, id, None);
        let group = group_shift(&p.blocks, id);
        if group.is_some() {
            // 群の中で光束が折り返すと、往路の範囲と戻りの範囲が隣り合う。1 つの範囲にまとめる（分けたままだと、
            // 折り返した玉の自動の玉 lensN と半端に重なって群のパラメータにならない。動き・移動は分けても同じ）
            spans.dedup_by(|b, a| {
                let joins = a[1] + 1 == b[0];
                if joins {
                    a[1] = b[1];
                }
                joins
            });
        }
        // 読込で作る玉（lens1 …）は液浸の間隔（空気でない媒質）をまたいで前後の玉を 1 つに数える。id のあるブロックの
        // 範囲と半端に重なるものは外す（ブロックの玉・群が優先。外さないと重なりの誤りでブロックのパラメータができない）
        let partly = |u: &lensbench_core::units::Unit| {
            u.auto
                && spans.iter().any(|a| {
                    u.spans.iter().any(|b| {
                        let apart = a[1] < b[0] || b[1] < a[0];
                        let nested =
                            (a[0] <= b[0] && b[1] <= a[1]) || (b[0] <= a[0] && a[1] <= b[1]);
                        !apart && !nested
                    })
                })
        };
        let mut dropped = Vec::new();
        while let Some(u) = s.units.iter().position(partly) {
            dropped.push(s.units[u].clone());
            s.remove_unit(u)?;
        }
        match s.define_unit(id, &spans, [0.0; 3]) {
            // 群の移動はもう厚さに入っているので、その分を玉・群の shift の今の値にする（状態ごとの群の位置を
            // `id.shift` で比べられるように）
            Ok(u) => {
                let shift = group.unwrap_or(0.0);
                s.edit_raw(|rx| {
                    rx.units[u].shift = shift;
                    Ok(())
                })?;
                for d in &dropped {
                    leftover_autos(&mut s, d, &spans)?;
                }
                if !dropped.is_empty() {
                    s.edit_raw(|rx| {
                        crate::twins::join_lenses(&mut rx.units, &map);
                        Ok(())
                    })?;
                }
            }
            Err(e) => {
                // 玉・群にならなければ、外した読込の玉を元に戻す
                for d in &dropped {
                    if let Ok(u) = s.define_unit(&d.name, &d.spans, d.pivot) {
                        let d = d.clone();
                        s.edit_raw(|rx| {
                            rx.units[u] = d;
                            Ok(())
                        })?;
                    }
                }
                warn.push(Note::new(
                    NoteKind::Unit,
                    Some(id.to_string()),
                    format!("block {id} is not made a lens or group parameter: {e}"),
                ));
            }
        }
    }
    // 裏返して置いた玉（id の無い玉の lens1 … も）
    let marks: Vec<bool> = s
        .units
        .iter()
        .map(|u| {
            u.spans
                .first()
                .is_some_and(|r| crate::turn::is_flipped(&s, &map, r))
        })
        .collect();
    s.edit_raw(|rx| {
        for (u, f) in rx.units.iter_mut().zip(marks) {
            u.flipped = f;
        }
        Ok(())
    })?;
    let rets = unplace_returns(&mut s, &map)?;
    apply_surface_edits(&mut s, &sites, &map, &p.blocks, &dirs)?;
    crate::faces::apply_picked_faces(&mut s, &p.picked, &map, &p.blocks, &dirs)?;
    let moved = replace_returns(&mut s, &mut map, &rets)?;
    link_returns(&mut s, &map)?;
    // 面の上書きは戻りを置き直す前の系でソルブを解いているので、置き直した系で解き直す
    if moved {
        s.resolve_links()?;
    }
    // 自動の半直径は、ここの変更が全部済んだ系で 1 回だけ求める（絞りを置いた所でも求めると、光線が途中で止まる系で組み立てが
    // 倍の時間になる）
    let (spacers, linked) = s.batch(|s| {
        let (w, stopped) = apply_surface_ops(s, &sites, &map, &zpicks)?;
        // マクロのソルブは半直径を読める
        if !s.macros.is_empty() {
            s.settle_semi();
        }
        // 間隔環で決まる空気の厚さ（コバ厚のソルブ）。部品の寸法は place_mechanics と同じに引く
        let spacers = crate::spacer::apply(
            s,
            &p.mechanics,
            &|k| mech_spec(&p.mechanics[k], env, &format!("mechanics {}", k + 1)).map(|x| x.spec),
            &c.gaps,
            &p.states,
        )?;
        // 往復でたどった同じ面を、最初のたどりの面のピックアップに（面の上書き・操作で置いたピックアップは残す）
        let mut linked = crate::twins::link(s, &map, &p.blocks)?;
        let gaps = (&c.gaps[..], &c.kept.inside[..]);
        let auto: BTreeSet<&str> = c.auto_airs.values().map(String::as_str).collect();
        linked.extend(crate::twins::name_blocks(
            s, &map, &p.blocks, gaps, &auto,
        )?);
        c.gaps.retain(|g| !auto.contains(g.0.as_str()));
        // 絞りはちょうど 1 つ: 通ったブロックの stop: i が 1 つ（絞りのブロックは絞りでない面になる）か、無ければ絞りのブロックが 1 つ
        let n = if stopped > 0 { stopped } else { c.nstop };
        if n != 1 {
            return Err(format!("{n} stops (exactly one is needed)").into());
        }
        warn.extend(w);
        if let Some(r) = &p.glrs {
            let g = match r {
                SurfAt::End(_) => surf_at_index(s, &map, r)?,
                SurfAt::Block(f) => {
                    let j = block_face_of(s, f, &map).map_err(|x| format!("glrs: {x}"))?;
                    if j.is_none() {
                        warn.push(Note::new(
                            NoteKind::Glrs,
                            Some(f.block.clone()),
                            format!(
                                "glrs: block {} not found, so the global reference stays at surface {}",
                                f.block, s.glrs
                            ),
                        ));
                    }
                    j
                }
            };
            if let Some(g) = g {
                s.edit_raw(|rx| {
                    rx.glrs = g;
                    Ok(())
                })?;
                // ZPL マクロは大域座標（RAGX など）を読めるので、基準の面を決めてから解き直す
                if !s.macros.is_empty() {
                    s.resolve_links()?;
                }
            }
        }
        crate::lens_edge::lens_edge_apertures(s)?;
        // 自動の半直径を光線から求める。機構部品の検査・描画・書き出しが使う
        s.update_semi();
        Ok((spacers, linked))
    })?;
    let mut mw = Vec::new();
    let mut fins = crate::finish::specs(p)?;
    let mut mech = place_mechanics(&s, p, env, &map, &spacers, &mut mw, &mut fins)?;
    {
        let specs: Vec<(usize, MechSpec)> = spacers
            .iter()
            .filter_map(|x| {
                let m = &p.mechanics[x.item];
                mech_spec(m, env, "").ok().map(|r| (x.item, r.spec))
            })
            .collect();
        let name = |k: usize| match p.mechanics[k].name.as_str() {
            "" => format!("of mechanics {}", k + 1),
            x => x.to_string(),
        };
        mw.extend(crate::spacer::notes(&s, &spacers, &specs, &name));
    }
    mech.extend(place_frames(&s, &c.frames, &map, &mut mw));
    warn.extend(Note::all(NoteKind::Mechanics, None, mw));
    let drawn = std::mem::take(&mut c.prisms.drawn);
    let sets = std::mem::take(&mut c.prisms.sets);
    let ports = std::mem::take(&mut c.prisms.ports);
    let splitters = std::mem::take(&mut c.kept.splitters);
    s.edit_raw(|rx| {
        rx.air_splitters = splitters;
        rx.mechanics = mech;
        rx.solids = drawn;
        rx.mirror_sets = sets;
        rx.ports = ports;
        Ok(())
    })?;
    if !fins.is_empty() {
        let fin = crate::finish::resolve(&s, &fins, &map);
        s.edit_raw(|rx| {
            rx.finishes = fin;
            Ok(())
        })?;
    }
    warn.extend(crate::expand_error::in_medium_notes(&s, &map));
    warn.extend(crate::expand_error::zero_stop_note(&s, &map));
    s.validate()?;
    Ok(Walk::Done(Box::new(Expansion {
        system: s,
        notes: warn,
        gaps: c.gaps,
        map,
        linked,
        detector,
    })))
}

/// 機構部品を系の面に置く（[`Project::mechanics`]）。ブロックが無い（状態で外したなど）部品は置かずに注意を出す。
/// spacers は空気を決める間隔環（[`crate::spacer::apply`]）で、前の面の当たる所に置く
pub(crate) fn place_mechanics(
    s: &System,
    p: &Project,
    env: &Env<'_>,
    map: &[SurfOrigin],
    spacers: &[crate::spacer::Spacer],
    warn: &mut Vec<String>,
    fins: &mut Vec<crate::finish::FinishSpec>,
) -> lensbench_core::Result<Vec<lensbench_core::mech::MechPart>> {
    let mut out = Vec::new();
    // 置いた部品の寸法（after でねじを見る）
    let mut specs: Vec<MechSpec> = Vec::new();
    for (k, m) in p.mechanics.iter().enumerate() {
        let tag = format!("mechanics {}", k + 1);
        let MechFound {
            spec,
            item: item_name,
            step: step_file,
            file,
            thread,
        } = mech_spec(m, env, &tag)?;
        // 保持する最初の素子の厚さ（最初の面から最後の面まで）。座に合わせるときだけ使う
        let held_t = || {
            m.holds
                .first()
                .and_then(|b| fwd_run(map, b))
                .map_or(0.0, |x| {
                    (x[0]..x[1])
                        .filter(|&j| j < s.surfaces.len() && !s.surfaces[j].is_coord_break())
                        .map(|j| s.surfaces[j].t)
                        .sum::<f64>()
                })
        };
        // 裏返す（z の大きい端から光が入る）。前面を受ける座は保持する素子の後ろの面を受ける座になる
        let spec = crate::fold_mech::oriented(spec, m.reversed);
        let name = crate::mech_source::called(&m.name, &item_name, k);
        let at = crate::place_at::mech_at(s, m).map_err(|e| format!("{tag}: {e}"))?;
        // 前の部品の後ろの端につなぐ
        if let Some(prev_name) = &m.after {
            if m.seat || m.on.is_some() {
                return Err(format!("{tag}: after can't be used with on or seat").into());
            }
            crate::fold_mech::no_after(&spec, &tag)?;
            if m.tilt != [0.0; 3] {
                return Err(format!(
                    "{tag}: tilt can't be used with after (it takes the previous part's tilt)"
                )
                .into());
            }
            let Some(before) = out
                .iter()
                .rposition(|p: &lensbench_core::mech::MechPart| &p.name == prev_name)
            else {
                return Err(format!("{tag}: the after part {prev_name} is not before it").into());
            };
            let (prev, prev_spec): (&lensbench_core::mech::MechPart, &MechSpec) =
                (&out[before], &specs[before]);
            let mut part0 = spec.part(&name, prev.surface, [0.0; 3], prev.tilt);
            let ends = (&prev_spec.back_thread, &spec.front_thread);
            let (overlap, necks) = match crate::screwed::join((prev, ends.0), (&part0, ends.1)) {
                Ok(j) => j,
                Err([why, hint]) => {
                    warn.push(format!(
                        "{tag}: the threads of the back end of {prev_name} ({why}) and the front end of {name} ({hint}) don't match"
                    ));
                    Default::default()
                }
            };
            let z = prev.z_range()[1] - overlap - part0.z_range()[0];
            use lensbench_core::math::{mm, rot};
            let r = mm(
                &mm(&rot(0, prev.tilt[0]), &rot(1, prev.tilt[1])),
                &rot(2, prev.tilt[2]),
            );
            let d = lensbench_core::math::mv(&r, [m.offset[0], m.offset[1], m.offset[2] + z]);
            part0.offset = [
                prev.offset[0] + d[0],
                prev.offset[1] + d[1],
                prev.offset[2] + d[2],
            ];
            if !part0.offset.iter().all(|v| v.is_finite()) {
                return Err(format!("{tag}: offset is not a number").into());
            }
            part0.holds = crate::held::faces(s, map, &m.holds, &tag, warn);
            part0.step = step_file;
            part0.step_flip = m.reversed;
            let [on_prev, on_part] = necks;
            out[before].necks.extend(on_prev);
            part0.necks.extend(on_part);
            fins.extend(crate::finish::mech(&part0.name, m));
            out.push(part0);
            specs.push(spec);
            continue;
        }
        // 光軸を折る部品: 保持する素子に入る光軸と出る光軸に沿う 2 つの部品（表の出たマウントは 1 つ）
        if crate::fold_mech::by_light(&spec) {
            let Some(two) = crate::fold_mech::parts(
                s, &p.blocks, m, &spec, &name, &step_file, &tag, map, warn,
            )?
            else {
                continue;
            };
            for (part, sp) in two {
                fins.extend(crate::finish::mech(&part.name, m));
                out.push(part);
                specs.push(sp);
            }
            continue;
        }
        let mut offset = at.map_or(m.offset, |a| a.1);
        // 座に合わせる: 保持する最初の素子の面が部品の座に当たるように置く（部品は素子の前面の頂点に置く）。面は座の縁の輪で
        // 当たるので、その矢高の分だけ頂点がずれる（[`crate::spacer::seat_sag`]）。後ろの面を受ける座は、後ろの面が当たり、
        // 前面は素子の厚さだけ前
        let seat_at = if m.seat {
            let hold = spec.holds.ok_or_else(|| {
                format!("{tag}: seat needs holds (the seat position) in the part size")
            })?;
            let b = m
                .holds
                .first()
                .ok_or_else(|| format!("{tag}: seat needs holds (the held element)"))?;
            let Some(x) = fwd_run(map, b) else {
                warn.push(format!("{tag}: no block {b}, not placed"));
                continue;
            };
            let faces: Vec<usize> = (x[0]..=x[1])
                .filter(|&j| j < s.surfaces.len() && !s.surfaces[j].is_coord_break())
                .collect();
            let (Some(&first), Some(&last)) = (faces.first(), faces.last()) else {
                warn.push(format!("{tag}: no block {b}, not placed"));
                continue;
            };
            // 素子の前面の頂点から見た座の z
            offset[2] -= if hold.seat_back {
                hold.seat_z
                    - held_t()
                    - crate::spacer::seat_sag(&s.surfaces[last], &spec, hold.seat_z, true)
            } else {
                hold.seat_z - crate::spacer::seat_sag(&s.surfaces[first], &spec, hold.seat_z, false)
            };
            Some(first)
        } else {
            None
        };
        // 間隔環: 前の面の、環の当たる半径の点（の z）に部品の z の小さい端を合わせる
        let spacer_at = spacers.iter().find(|x| x.item == k).map(|x| {
            let z0 = spec.part(&name, x.surf, [0.0; 3], [0.0; 3]).z_range()[0];
            offset[2] += crate::spacer::contact_sag(&s.surfaces[x.surf], x.radius, true) - z0;
            x.surf
        });
        let surface = match (seat_at.or(spacer_at).or(at.map(|a| a.0)), &m.on) {
            (Some(j), _) => j,
            (None, Some(on)) => {
                match block_face(s, &on.block, on.surface, map)
                    .map_err(|e| format!("{tag}: {e}"))?
                {
                    Some(j) => j,
                    None => {
                        warn.push(format!("{tag}: no block {}, not placed", on.block));
                        continue;
                    }
                }
            }
            // 省略は系の最初の面
            (None, None) => 1.min(s.image()),
        };
        let tilt = at.map_or(m.tilt, |a| a.2);
        if !offset.iter().chain(&tilt).all(|v| v.is_finite()) {
            return Err(format!("{tag}: offset or tilt is not a number").into());
        }
        let mut part = spec.part(&name, surface, offset, tilt);
        part.holds = crate::held::faces(s, map, &m.holds, &tag, warn);
        part.step = step_file;
        part.step_flip = m.reversed;
        if let (true, Some(h)) = (m.seat, spec.holds) {
            part.seat_kind = h.seat_kind;
        }
        // 玉を保持する部品には、同じカタログの同じねじの間隔環の品（保持する玉の間の確認で近い組を選ぶ）
        if spec.holds.is_some() {
            if let (Some(f), Some(t)) = (&file, &thread) {
                part.spacers = crate::spacer::stock(f, t);
            }
        }
        fins.extend(crate::finish::mech(&part.name, m));
        out.push(part);
        specs.push(spec);
    }
    Ok(out)
}

/// 枠付きのユーザーカタログの品の枠を、ガラスの最初の面に置く（枠の座 `holds.seat_z` をガラスの前面に合わせる）。
/// 保持する素子はその品の面（map で品の番号を持つ面）
pub(crate) fn place_frames(
    s: &System,
    frames: &[(String, MechSpec)],
    map: &[SurfOrigin],
    warn: &mut Vec<String>,
) -> Vec<lensbench_core::mech::MechPart> {
    let mut out = Vec::new();
    for (k, (name, f)) in frames.iter().enumerate() {
        let tag = format!("{name} mount");
        if let Err(e) = f.validate() {
            warn.push(format!("{tag}: {e} (not placed)"));
            continue;
        }
        let faces: Vec<usize> = (0..s.surfaces.len().min(map.len()))
            .filter(|&j| map[j].frame == Some(k) && !s.surfaces[j].is_coord_break())
            .collect();
        let Some(&first) = faces.first() else {
            continue;
        };
        // ガラスの厚さ（最初の面から最後の面まで）。後ろの面を受ける座だけ使う
        let t: f64 = faces[..faces.len() - 1]
            .iter()
            .map(|&j| s.surfaces[j].t)
            .sum();
        let seat = f.holds.map_or(0.0, |h| h.front_z(t));
        let mut part = f.part(&tag, first, [0.0, 0.0, -seat], [0.0; 3]);
        part.holds = crate::held::item_faces(s, map, k);
        out.push(part);
    }
    out
}

/// id の群（ブロックの群・.zmx の取り込みの中の群）の移動
pub(crate) fn group_shift(blocks: &[Block], id: &str) -> Option<f64> {
    for b in blocks {
        match b {
            Block::Group {
                id: g,
                shift,
                blocks,
                ..
            } => {
                if g == id {
                    return Some(*shift);
                }
                if let Some(v) = group_shift(blocks, id) {
                    return Some(v);
                }
            }
            Block::Import { groups, .. } => {
                if let Some(g) = groups.iter().find(|g| g.id == id) {
                    return Some(g.shift);
                }
            }
            Block::Splitter { spec, .. } => {
                for arm in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    if let Some(v) = group_shift(arm, id) {
                        return Some(v);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// zmx ブロックで取り込んだ面のピックアップと厚さのソルブを、展開した系の面番号に付け替えて残す。
/// 元か先が取り込んだ範囲の外にあるもの、展開で値の関係が崩れたもの（群の移動で厚さが変わったなど）は
/// 値で固定し、説明を返す。org[i] は展開した系の面 i + 1 の出どころ。物体空間の媒質の注意（[`crate::zmx_links::carry_object`]）
/// も別に返す
pub(crate) fn keep_pickups(
    s: &mut System,
    org: &[Option<(usize, usize)>],
    zpicks: &[ZmxLinks],
) -> lensbench_core::Result<(Vec<String>, Vec<String>)> {
    let mut at: HashMap<(usize, usize), usize> = HashMap::new();
    for (i, o) in org.iter().enumerate() {
        if let Some(k) = o {
            // 同じ取り込みで同じ面が 2 回出ることはない
            at.insert(*k, i + 1);
        }
    }
    let medium = crate::zmx_links::carry_object(s, zpicks, &mut at)?;
    let mut warn = Vec::new();
    crate::zmx_links::carry_coord_returns(s, zpicks, &at, &mut warn)?;
    for (inst, z) in zpicks.iter().enumerate() {
        let (label, picks) = (&z.label, &z.pickups);
        for q in picks {
            let (Some(&dst), src) = (at.get(&(inst, q.dst)), at.get(&(inst, q.src))) else {
                continue; // 先が取り込んでいない面
            };
            let Some(&src) = src else {
                warn.push(format!(
                    "import {label}: surface {} {:?} is a pickup from surface {} outside the range (fixed to the value)",
                    q.dst, q.what, q.src
                ));
                continue;
            };
            // 鏡のあと（向きが逆、sign = −1）で取り込むと、曲率・厚さ・x と y の傾きの符号が変わる。先 dst' = σd·dst、元 src' = σs·src
            // （σ は量の符号が変われば sign、変わらなければ 1）なら、dst = a·src + b は dst' = (σd·σs·a)·src' + σd·b。
            // 向きから決めた組を先に試し、合わなければほかの符号の組を試す
            let sigma = |j: usize, k| match crate::zmx_links::turns(&s.surfaces[j], k) {
                true => z.sign,
                false => 1.0,
            };
            let (sd, ss) = (sigma(dst, q.what), sigma(src, q.from.unwrap_or(q.what)));
            let mut cands = vec![Pickup {
                dst,
                src,
                scale: sd * ss * q.scale,
                offset: sd * q.offset,
                ..*q
            }];
            for (a, b) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                let c = Pickup {
                    dst,
                    src,
                    scale: a * q.scale,
                    offset: b * q.offset,
                    ..*q
                };
                if !cands.contains(&c) {
                    cands.push(c);
                }
            }
            match cands.iter().position(|c| c.holds(s)) {
                Some(0) => s.edit_raw(|rx| {
                    rx.pickups.push(cands[0]);
                    Ok(())
                })?,
                Some(k) => {
                    // 向きから決めた組と違う符号で値が合った（元の値が 0 だと符号を区別できない）
                    s.edit_raw(|rx| {
                        rx.pickups.push(cands[k]);
                        Ok(())
                    })?;
                    warn.push(format!(
                        "import {label}: the sign of the scale and offset of surface {} {:?} (from surface {}) was chosen by matching values (scale {}, offset {}); check it is as intended",
                        q.dst, q.what, q.src, cands[k].scale, cands[k].offset
                    ));
                }
                None => warn.push(format!(
                    "import {label}: the value relation of surface {} {:?} (from surface {}) changed in the expansion (fixed to the value)",
                    q.dst, q.what, q.src
                )),
            }
        }
    }
    if !s.pickups.is_empty() {
        s.resolve_links()?;
    }
    let moff = crate::zmx_links::carry_macros(s, zpicks, &at, &mut warn)?;
    // ソルブ（厚さ・曲率）: 関わる面（厚さは次の面、玉のパワーは前の面、基準の面）が同じ並びで取り込まれていれば
    // 残し、展開した系で解き直す（雛形の像面の手前の面の厚さのソルブは、展開した系でも像面の手前にあれば残す）
    for (inst, z) in zpicks.iter().enumerate() {
        for q in &z.solves {
            let Some(&k) = at.get(&(inst, q.surf)) else {
                continue;
            };
            // 雛形の面 j が、展開した系で面 k からの同じずれにあるか
            let same = |j: usize| -> bool {
                at.get(&(inst, j))
                    .is_some_and(|&n| n as i64 - k as i64 == j as i64 - q.surf as i64)
            };
            use lensbench_core::solves::SolveKind as Sk;
            let mut ok = true;
            // 位置ソルブは高さを見ないので次の面は要らない（基準の面との間が並んでいればよい）
            if !q.kind.is_curv() && !matches!(q.kind, Sk::Position { .. }) {
                ok &= same(q.surf + 1) || (q.surf + 1 == z.image && k + 1 == s.image());
            }
            if matches!(q.kind, Sk::ElementPower { .. }) {
                ok &= q.surf >= 1 && same(q.surf - 1);
            }
            let mut kind = q.kind;
            crate::zmx_links::shift_macro(&mut kind, moff[inst]);
            if let Some(o) = q.kind.other_surface() {
                ok &= same(o);
                // 基準の面との距離で決まるものは、間の面（基準の面が後ろでも）も並んで取り込まれていること
                if matches!(
                    q.kind,
                    Sk::Position { .. }
                        | Sk::CenterOfCurvature { .. }
                        | Sk::ConcentricSurface { .. }
                        | Sk::ConcentricRadius { .. }
                ) {
                    ok &= (o.min(q.surf)..=o.max(q.surf)).all(same);
                }
                if let Some(&n) = at.get(&(inst, o)) {
                    kind = kind.with_other_surface(n);
                }
            }
            if ok {
                s.edit_raw(|rx| {
                    rx.solves.push(Solve { surf: k, kind });
                    Ok(())
                })?;
            } else {
                warn.push(format!(
                    "import {}: the solve of surface {} ({:?}) involves surfaces outside the range or far away (fixed to the value)",
                    z.label, q.surf, q.kind
                ));
                warn.extend(z.stopped_solve(q));
            }
        }
    }
    if !s.solves.is_empty() || !s.macro_parms.is_empty() {
        let val = |s: &System, q: &Solve| {
            let d = &s.surfaces[q.surf];
            if q.kind.is_curv() {
                d.c
            } else {
                d.t
            }
        };
        let before: Vec<f64> = s.solves.iter().map(|q| val(s, q)).collect();
        s.resolve_links()?;
        for (q, b) in s.solves.iter().zip(before) {
            let a = val(s, q);
            if (a - b).abs() > 1e-9 * (1.0 + b.abs()) {
                let what = if q.kind.is_curv() {
                    "curvature"
                } else {
                    "thickness"
                };
                warn.push(format!(
                    "solved the {what} of surface {} again with the solve ({}, value {}): {b} → {a}",
                    q.surf,
                    lensbench_core::solves::solve_kind_info(q.kind).0,
                    q.kind.value()
                ));
            }
        }
    }
    Ok((warn, medium))
}

/// 面 j のガラス mat がカタログに無い誤り（符号 [`code::GLASS_NOT_FOUND`]）
fn glass_missing(j: usize, mat: &str) -> lensbench_core::Error {
    lensbench_core::Error::Invalid(format!(
        "surface {j}: glass {mat} is not in the catalogs{HINT}"
    ))
    .with_code(code::GLASS_NOT_FOUND)
}

/// 外した読込の玉 d の範囲のうち、ブロックの範囲 taken の外に残った所（端の座標ブレークを除き、面が 2 つ以上）を、
/// 読込の玉に作り直す（液浸の間隔の後ろの id の無い玉が、玉のパラメータを失わないように）。名前は d の名前、
/// 2 つ目からは `_2` … を付ける（ブロックの id と同じ名前なら、空いている名前）。作れなければ（範囲が重なる）作らない
fn leftover_autos(
    s: &mut System,
    d: &lensbench_core::units::Unit,
    taken: &[[usize; 2]],
) -> lensbench_core::Result<()> {
    let mut pieces = Vec::new();
    for b in &d.spans {
        let mut lo = b[0];
        let mut cuts: Vec<[usize; 2]> = taken
            .iter()
            .filter(|a| !(a[1] < b[0] || b[1] < a[0]))
            .copied()
            .collect();
        cuts.sort();
        for a in cuts.iter().chain(std::iter::once(&[b[1] + 1, b[1] + 1])) {
            if a[0] > lo {
                pieces.push([lo, a[0] - 1]);
            }
            lo = lo.max(a[1] + 1);
        }
    }
    let mut k = 0;
    for [mut lo, mut hi] in pieces {
        while lo < hi && s.surfaces[lo].is_coord_break() {
            lo += 1;
        }
        while hi > lo && s.surfaces[hi].is_coord_break() {
            hi -= 1;
        }
        if hi <= lo {
            continue;
        }
        k += 1;
        let name = if k == 1 {
            d.name.clone()
        } else {
            format!("{}_{k}", d.name)
        };
        let name = match s.find_unit(&name) {
            Some(_) => s.free_lens_name(),
            None => name,
        };
        if let Ok(u) = s.define_unit(&name, &[[lo, hi]], [0.0; 3]) {
            s.edit_raw(|rx| {
                rx.units[u].auto = true;
                Ok(())
            })?;
        }
    }
    Ok(())
}
