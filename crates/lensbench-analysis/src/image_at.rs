//! 像面で決まる解析の共通の設定 `image_at`: 文書を変えずに、途中の面を通った直後の光を、その面から離れた平らな像面で評価する
//! （[`lensbench_core::system::ImageAt`]）。受ける解析は [`crate::Analysis::at_image`]。
//!
//! 解析には、像面を置き直した系と、同じように置き直して読む読み方を渡す。像面に置いた検出器（カメラ）は、
//! 途中の面にはないものとする

use crate::registry::{BlockMap, Cx, Source, Variant};
use lensbench_core::system::ImageAt;
use lensbench_core::{invalid, Error, Result, System};
use serde_json::Value;
use std::borrow::Cow;

/// 設定の鍵
pub const KEY: &str = "image_at";

/// 設定 params から `image_at` を分ける。像面で決まらない解析 name に与えたら誤り
pub(crate) fn split<'v>(
    name: &str,
    at_image: bool,
    params: &'v Value,
) -> Result<(Option<ImageAt>, Cow<'v, Value>)> {
    let Some(v) = params.get(KEY) else {
        return Ok((None, Cow::Borrowed(params)));
    };
    let mut rest = params.clone();
    if let Value::Object(m) = &mut rest {
        m.remove(KEY);
    }
    if v.is_null() {
        return Ok((None, Cow::Owned(rest)));
    }
    if !at_image {
        invalid!("settings of {name}: {KEY} is only for analyses at the image surface");
    }
    // 面の番号は元の系のもの。解析ごとの surface と重ねると、像面を置き直した系の番号になって別の面を指す
    if rest.get("surface").is_some_and(|x| !x.is_null()) {
        invalid!("settings of {name}: give either surface or {KEY}, not both");
    }
    let at = serde_json::from_value(v.clone())
        .map_err(|e| Error::Invalid(format!("settings of {name}: {KEY}: {e}")))?;
    Ok((Some(at), Cow::Owned(rest)))
}

/// 設定のスキーマ s に `image_at` を足す
pub(crate) fn add_schema(s: &mut Value, mut at: Value) {
    if let Value::Object(m) = &mut at {
        m.remove("$schema");
        m.remove("title");
        m.insert(
            "description".into(),
            "Evaluate the light just after an intermediate surface instead of at the image".into(),
        );
    }
    if !s["properties"].is_object() {
        s["properties"] = Value::Object(Default::default());
    }
    s["properties"][KEY] = serde_json::json!({ "anyOf": [at, { "type": "null" }] });
}

/// 視野を像高から角度などへ固定すると、視野の単位の設定 sizes の数は別の大きさになる。黙って読み替えずに断る
pub(crate) fn check_sizes(from: &System, to: &System, sizes: &[&str]) -> Result<()> {
    if from.field_type != to.field_type && !sizes.is_empty() {
        let names = sizes.join(", ");
        invalid!("{names}: a size in field units can't be given at an intermediate surface when the image sets the fields (leave it out, or give the fields as angles or object heights)");
    }
    Ok(())
}

/// 像面を at に置き直した系と読み方で f を呼ぶ。返す組の 2 つ目は注意
/// sizes は与えられた、視野の単位の設定
pub(crate) fn with<R>(
    cx: &Cx<'_>,
    at: &ImageAt,
    sizes: &[&str],
    f: impl FnOnce(&Cx<'_>) -> Result<R>,
) -> Result<(R, Vec<String>)> {
    let (s, notes) = cx.system.image_at(at)?;
    check_sizes(cx.system, &s, sizes)?;
    let detector = at.surface.index(cx.system)? == cx.system.image();
    let src = cx.source.map(|inner| Placed {
        inner,
        at,
        detector,
    });
    let cx = Cx {
        system: &s,
        source: src.as_ref().map(|x| x as &dyn Source),
    };
    Ok((f(&cx)?, notes))
}

/// 読んだ系の像面を置き直す読み方
struct Placed<'a> {
    inner: &'a dyn Source,
    at: &'a ImageAt,
    /// 像面の検出器を使うか（像面からずらしただけのとき）
    detector: bool,
}

impl Source for Placed<'_> {
    fn is_project(&self) -> bool {
        self.inner.is_project()
    }
    fn states(&self) -> Result<Vec<String>> {
        self.inner.states()
    }
    fn beams(&self) -> Result<Vec<String>> {
        self.inner.beams()
    }
    fn state(&self) -> Option<String> {
        self.inner.state()
    }
    fn paths(&self) -> Result<Vec<String>> {
        self.inner.paths()
    }
    fn path(&self) -> Option<String> {
        self.inner.path()
    }
    fn load(&self, v: &Variant, notes: &mut Vec<String>) -> Result<System> {
        let (s, n) = self.inner.load(v, notes)?.image_at(self.at)?;
        notes.extend(n);
        Ok(s)
    }
    // 面ごとの並び（lens_faces・block_map・load_extra_beam）は、面を消した系と合わないので既定（なし）のまま
    fn bom_items(
        &self,
        v: &Variant,
        notes: &mut Vec<String>,
    ) -> Result<Option<(Vec<Value>, System)>> {
        self.inner.bom_items(v, notes)
    }
    fn block_map(&self, _: &Variant) -> Result<Option<BlockMap>> {
        Ok(None)
    }
    fn detector_block(&self, v: &Variant) -> Result<Option<(Option<Value>, Vec<String>)>> {
        if self.detector {
            self.inner.detector_block(v)
        } else {
            Ok(None)
        }
    }
    fn project_text(&self) -> Result<Option<String>> {
        self.inner.project_text()
    }
    fn project_devices(&self, notes: &mut Vec<String>) -> Result<Option<String>> {
        self.inner.project_devices(notes)
    }
    fn glass_dirs(&self) -> &[std::path::PathBuf] {
        self.inner.glass_dirs()
    }
    fn motions(&self) -> Result<Vec<(String, Option<f64>)>> {
        self.inner.motions()
    }
    fn iris(&self) -> Result<Option<f64>> {
        self.inner.iris()
    }
    fn f_number_without_state(&self) -> Result<Option<f64>> {
        self.inner.f_number_without_state()
    }
    fn system_hash(&self, s: &System) -> Result<String> {
        self.inner.system_hash(s)
    }
}
