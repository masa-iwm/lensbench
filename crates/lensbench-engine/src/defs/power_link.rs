//! 光束をつなぐ光源（`sources` の `from_beam`）を解く: つなぐ元の光束の系を読み、その光源（ファイバーの端）から
//! 像面の点のファイバーへの単一モードの結合効率を波長ごとに求め、パワーとスペクトルにする

use lensbench_analysis::fiber::{fiber_coupling, FiberOpts};
use lensbench_analysis::{Source, Variant};
use lensbench_core::coating::{Coatings, C64};
use lensbench_core::system::Launch;
use lensbench_core::{Error, FieldSel, Result, System};
use lensbench_project::light::Spectrum;
use lensbench_project::{LightSource, Project};
use serde_json::{json, Value};

/// 結合効率の方向の格子（片側の点の数、`fiber-coupling` の既定）
const GRID: usize = 101;

/// 光源 src を解いたもの（光束をつながない光源はそのまま）と、つないだときの内訳（結果の `from_beam`）。
/// つなぐ元の光束の光源もつないでいれば先に解く（輪はプロジェクトを読むときに断っている）。ファイバーを置く点は
/// つなぎの視野（`from_beam` の `field`）で決め、解析で選ぶ視野によらない
pub(super) fn resolve(
    file: &dyn Source,
    p: &Project,
    src: &LightSource,
    notes: &mut Vec<String>,
) -> Result<(LightSource, Value)> {
    let Some(link) = &src.from_beam else {
        return Ok((src.clone(), Value::Null));
    };
    let up = p.beam_source(Some(&link.beam))?;
    let (up, _) = resolve(file, p, up, notes)?;
    // 元が公称の波長だけの光源なら、つないだ先は表になるのでここで注意（先の光束にも出す）
    if let Some(n) = up.spectrum.as_ref().and_then(|x| x.note()) {
        let n = format!("source {}: {n}", up.id);
        if !notes.contains(&n) {
            notes.push(n);
        }
    }
    let v = Variant {
        beam: Some(link.beam.clone()),
        ..Default::default()
    };
    let s = file.load(&v, notes)?;
    let up_w = up.power()?;
    let sw = up.spectral_weights(&s.wavelengths, &s.weights)?;
    if link.field > s.fields.len() {
        return Err(Error::Invalid(format!(
            "source {}: from_beam field {} (beam {} has {} fields)",
            src.id,
            link.field,
            link.beam,
            s.fields.len()
        )));
    }
    let (from, to) = fiber_points(&s, FieldSel::Index(link.field - 1))?;
    let co = Coatings::for_system(&s)?;
    let loss = 10f64.powf(-link.loss_db / 10.0);
    let pol = s.input_pol.jones();
    let mut rows = Vec::new();
    let mut table: Vec<[f64; 2]> = Vec::new();
    for (w, &x) in sw.iter().enumerate() {
        let l = s.wavelengths[w];
        let emitted = up_w * x;
        let mut eta = 0.0;
        if x > 0.0 {
            let na = |q: &LightSource| q.fiber_na(l).unwrap_or(f64::NAN);
            let o = FiberOpts {
                // 出方の NA は物体・像の媒質の中の sin、結合の NA は n·sin
                na_source: s.n(0)[w] * na(&up),
                na_receiver: s.image_index(w) * na(src),
                source: from,
                receiver: to,
                grid: GRID,
                ..Default::default()
            };
            let c = fiber_coupling(&s, w, &o, Some(&co))?;
            notes.extend(c.warning());
            // 膜の透過込みの重なり。入射の偏光が決まっていればその偏光、無ければ x と y の平均
            let (one, zero) = (C64::new(1.0, 0.0), C64::new(0.0, 0.0));
            eta = match pol {
                Some(e) => c.eta_pol(e),
                None => c
                    .eta_pol([one, zero])
                    .zip(c.eta_pol([zero, one]))
                    .map(|(a, b)| 0.5 * (a + b)),
            }
            .unwrap_or(c.eta);
        }
        let out = emitted * eta * loss;
        rows.push(json!({ "um": l, "emitted_w": emitted, "eta": eta, "power_w": out }));
        match table.iter_mut().find(|t| t[0] == l) {
            Some(t) => t[1] += out,
            None => table.push([l, out]),
        }
    }
    table.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let total: f64 = table.iter().map(|t| t[1]).sum();
    if !(total > 0.0 && total.is_finite()) {
        return Err(Error::Invalid(format!(
            "source {}: beam {} puts no power into its fiber (from_beam)",
            src.id, link.beam
        )));
    }
    let mut out = src.clone();
    out.power_w = Some(total);
    out.from_beam = None;
    out.spectrum = Some(Spectrum::Table(table));
    let info = json!({
        "beam": link.beam, "field": link.field, "source": up.id, "source_power_w": up_w,
        "loss_db": link.loss_db,
        "fiber_at": to, "power_w": total, "wavelengths": rows,
    });
    Ok((out, info))
}

/// つなぐ元の光束の送り側のファイバーの点（物体面の局所座標）と、受け側の点（像面の局所座標、視野 field の
/// 主光線が主波長で届く点）。ケラレ係数は使わない
fn fiber_points(s: &System, field: FieldSel) -> Result<([f64; 2], [f64; 2])> {
    if s.infinite() {
        return Err(Error::Invalid(
            "the beam a source links from needs a finite object (its fiber sits at the object point)"
                .into(),
        ));
    }
    let (hx, hy) = s.field_sel_norm(field, s.primary)?;
    let l = Launch::Pupil {
        spec: s.object_spec(hx, hy)?,
        signed: false,
        px: &[0.0],
        py: &[0.0],
        vig: Some([0.0; 5]),
        hxy: Some((hx, hy)),
    };
    let t = s.trace_launch(&l, s.primary, None, false);
    if !t.ok(0) {
        return Err(Error::Invalid(
            "the chief ray of the beam a source links from doesn't reach the image".into(),
        ));
    }
    let f = s.object_frame();
    let d = [
        t.p0[0][0] - f.o[0],
        t.p0[0][1] - f.o[1],
        t.p0[0][2] - f.o[2],
    ];
    // 物体の座標系の軸（回転の列）への射影
    let from = [
        f.r[0][0] * d[0] + f.r[1][0] * d[1] + f.r[2][0] * d[2],
        f.r[0][1] * d[0] + f.r[1][1] * d[1] + f.r[2][1] * d[2],
    ];
    let r = &t.rays[0];
    Ok((from, [r.xyz[0], r.xyz[1]]))
}
