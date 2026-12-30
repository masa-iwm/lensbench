//! 面を入れた・消した後の、面の番号の付け替え。面の番号を持つ欄は [`Prescription`] のあちこちにあるので、欄を全部並べて
//! 書く（[`Prescription`] に欄を足すと、ここで扱いを決めるまでビルドが通らない）

use crate::param::Target;
use crate::surface::Surface;
use crate::system::{FieldCond, FieldType, Prescription};

impl Prescription {
    /// 面 at の前に面の並び v を入れ、面の番号を付け替える（at を最初の面とする玉・群の範囲には含めない）。値は求め直さない
    pub fn insert_surfaces(&mut self, at: usize, v: Vec<Surface>) {
        let n = v.len();
        self.surfaces.splice(at..at, v);
        let m = |j: usize| if j >= at { j + n } else { j };
        self.move_surface_numbers(m);
        for sp in self.units.iter_mut().flat_map(|u| &mut u.spans) {
            *sp = sp.map(m);
        }
    }

    /// 面の番号を持つ欄を m（前の番号 → 後の番号）で付け替える。玉・群の範囲だけは、範囲の端に入れた面を含めるかが
    /// 呼ぶ側で違うので触らない。消した面を指す欄は、先に外しておく（[`Prescription::drop_place_returns`] など）
    pub(crate) fn move_surface_numbers(&mut self, m: impl Fn(usize) -> usize) {
        self.renumber_place_returns(&m);
        let Prescription {
            surfaces,
            field_type,
            glrs,
            pickups,
            solves,
            macro_parms,
            names,
            surface_names,
            block_gaps,
            mechanics,
            solids,
            mirror_sets,
            ports,
            finishes,
            configs,
            // 上で付け替えた
            place_returns: _,
            // 呼ぶ側が決める
            units: _,
            // 面の番号を持たない
            wavelengths: _,
            weights: _,
            primary: _,
            fields: _,
            field_norm: _,
            aperture: _,
            telecentric: _,
            aiming: _,
            glasses: _,
            temperature: _,
            pressure: _,
            ropd: _,
            apodization: _,
            aim_pupil: _,
            input_pol: _,
            glass_template: _,
            afocal: _,
            afocal_unit: _,
            vig_interp: _,
            projection: _,
            floating_clip: _,
            mech_clip: _,
            field_wave: _,
            coating_file: _,
            coat_tables: _,
            coating_tables: _,
            name: _,
            adjust_index: _,
            macros: _,
            macro_notes: _,
            import_notes: _,
            air_splitters: _,
        } = self;
        let mv = |j: &mut usize| *j = m(*j);
        let target = |t: &mut Target| {
            if let Target::Surf(j) = t {
                *j = m(*j);
            }
        };
        surfaces
            .iter_mut()
            .filter_map(|d| d.coord_return.as_mut())
            .for_each(|c| mv(&mut c.surf));
        match field_type {
            FieldType::Solve(FieldCond::Position { surf }) => mv(surf),
            FieldType::Solve(FieldCond::DirSum { s1, s2 } | FieldCond::DirDiff { s1, s2 }) => {
                mv(s1);
                mv(s2);
            }
            _ => {}
        }
        mv(glrs);
        for p in pickups {
            mv(&mut p.src);
            mv(&mut p.dst);
        }
        for q in solves {
            mv(&mut q.surf);
            if let Some(o) = q.kind.other_surface() {
                q.kind = q.kind.with_other_surface(m(o));
            }
        }
        macro_parms.iter_mut().for_each(|q| mv(&mut q.surf));
        names.iter_mut().for_each(|n| target(&mut n.param.target));
        surface_names.iter_mut().for_each(|n| mv(&mut n.surface));
        block_gaps.iter_mut().for_each(mv);
        for p in mechanics {
            mv(&mut p.surface);
            p.holds.iter_mut().for_each(mv);
        }
        for d in solids {
            mv(&mut d.surface);
            d.surfaces.iter_mut().for_each(mv);
        }
        mirror_sets.iter_mut().flatten().for_each(mv);
        ports.iter_mut().for_each(|p| mv(&mut p.surface));
        for f in finishes {
            f.surface.iter_mut().chain(&mut f.edge).for_each(mv);
        }
        for r in configs.iter_mut().flat_map(|c| &mut c.rows) {
            target(&mut r.param.target);
            r.picks
                .iter_mut()
                .filter_map(|q| q.row.as_mut())
                .for_each(|q| target(&mut q.target));
        }
    }
}
