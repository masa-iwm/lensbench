//! 物体面・像面の行（[`Project::object`]・[`Project::image`]）の面の値を、系の面と同じ名前で変える
//! （レンズデータの表・面の設定の欄から）。厚さは書かない（物体面の厚さは物体距離、像面の後は何も無い）

use crate::edit_spec::EndSurf;
use crate::sysfile_v2::Row;
use crate::Project;
use serde_json::{Map, Value};

impl Project {
    /// 物体面・像面の行の面の値を変える。fields は系の面の値の名前（[`lensbench_core::edit::SURF_FIELDS`]、
    /// serve の `set_surface` と同じ）と面のデータの項目（`set_surface_data` と同じ、`ap`・`before` など）。
    /// j は誤りの文に書く系の面の番号。変えられなければ誤りで、行は変えない
    pub fn set_end_fields(
        &mut self,
        end: EndSurf,
        j: usize,
        fields: &Map<String, Value>,
    ) -> Result<(), String> {
        let image = end == EndSurf::Image;
        let slot = match end {
            EndSurf::Object => &mut self.object,
            EndSurf::Image => &mut self.image,
        };
        let row = end_row(slot.as_deref(), image, j, fields)?;
        *slot = row.map(Box::new);
        Ok(())
    }
}

/// 行 row（無ければ平面）に fields を当てた行（既定と同じなら None）
fn end_row(
    row: Option<&Row>,
    image: bool,
    j: usize,
    fields: &Map<String, Value>,
) -> Result<Option<Row>, String> {
    let what = if image { "image" } else { "object" };
    let mut r = row.cloned().unwrap_or_default();
    r.object = false;
    r.image = false;
    let mut d = crate::sysfile_v2::read::surface(r).map_err(|e| format!("{what}: {e}"))?;
    let (named, data): (Map<String, Value>, Map<String, Value>) = fields
        .clone()
        .into_iter()
        .partition(|(k, _)| lensbench_core::edit::SURF_FIELDS.contains(&k.as_str()));
    if !named.is_empty() {
        let f = crate::edit_ops::surf_fields_map(&named).map_err(|e| e.to_string())?;
        lensbench_core::edit::set_end_surface_fields(&mut d, j, image, &f)
            .map_err(|e| e.to_string())?;
    }
    if !data.is_empty() {
        // 書式に無い値（厚さ・絞り・物体面の傾き偏心・像面の後の媒質）
        let why = if ["t", "stop"].iter().any(|k| data.contains_key(*k)) {
            Some("the thickness and stop of the object and image surfaces can't be changed")
        } else if !image && (data.contains_key("before") || data.contains_key("after")) {
            Some("the object surface can't be tilted or decentered")
        } else if image && data.contains_key("after") {
            Some("the tilt and decenter after the image surface can't be changed")
        } else if image && data.contains_key("mat") {
            Some("the image surface has no medium after it")
        } else {
            None
        };
        if let Some(why) = why {
            return Err(why.into());
        }
        d = crate::edit_ops::surface_with_data(&d, &data).map_err(|e| e.to_string())?;
    }
    if d.typ() == lensbench_core::surface::SurfType::CoordBrk {
        return Err("the object and image surfaces can't be coordinate breaks".into());
    }
    d.t = 0.0;
    let out = crate::sysfile_v2::write::surface_row(&d, false)?;
    if image && out.medium.is_some() {
        return Err("the image surface has no medium after it".into());
    }
    Ok((out != Row::default()).then_some(out))
}
