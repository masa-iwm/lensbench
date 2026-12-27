//! The coatings read for a system, and carrying them over to the systems derived from it

use std::sync::{Arc, OnceLock};

use lensbench_core::coating::Coatings;
use lensbench_core::system::System;
use lensbench_core::RwLockExt as _;
use pyo3::prelude::*;

use crate::{err, PySystem};

/// The coatings read for a system (shared by cloned and derived systems)
pub type CoatCell = Arc<OnceLock<Result<Coatings, String>>>;

/// A reference to the coatings read ([`PySystem::coatings`])
pub struct CoatRef(CoatCell);

impl std::ops::Deref for CoatRef {
    type Target = Coatings;
    fn deref(&self) -> &Coatings {
        // coatings() が Ok を確かめてから作る
        self.0
            .get()
            .and_then(|r| r.as_ref().ok())
            .expect("膜を読んだ後")
    }
}

/// Whether the parts of the system that coating loading depends on changed (coatings, media boundaries, coating file, the system's coating table)
pub(crate) fn coat_changed(a: &System, b: &System) -> bool {
    a.coating_file != b.coating_file
        || a.coating_tables != b.coating_tables
        || a.coat_tables != b.coat_tables
        || lensbench_core::coating::media_keys(a).0 != lensbench_core::coating::media_keys(b).0
}

impl PySystem {
    /// Make a system changed from base, whose coatings read are coat (carried over unless something they depend on changed)
    pub(crate) fn derived(sys: System, base: &System, coat: CoatCell) -> Self {
        let keep = !coat_changed(base, &sys);
        PySystem::new(sys, if keep { coat } else { CoatCell::default() })
    }

    /// The current system and its coatings read (carried over to derived systems). Both are taken under the lock of the
    /// system, and every change of the coatings is made under it too, so the two belong together
    pub fn sys_and_coat(&self) -> (Arc<System>, CoatCell) {
        self.sys(); // 後回しにした自動の半直径を先に求め直す
        let g = self.sys.read_ok();
        let coat = self.coat.read_ok().clone();
        (g.clone(), coat)
    }

    /// The coatings of s, a system taken from here with [`PySystem::sys`] (read on the first call, without the GIL).
    /// If another thread has changed the coatings since s was taken, they are read for s alone: the shared cell belongs to
    /// the current system
    pub fn coatings(&self, py: Python<'_>, s: &System) -> PyResult<CoatRef> {
        let (now, shared) = self.sys_and_coat();
        let cell = if std::ptr::eq(&*now, s) || !coat_changed(&now, s) {
            shared
        } else {
            CoatCell::default()
        };
        py.detach(|| {
            cell.get_or_init(|| Ok(Coatings::for_system(s)?));
        });
        if let Some(Err(e)) = cell.get() {
            return Err(err(e));
        }
        Ok(CoatRef(cell))
    }
}
