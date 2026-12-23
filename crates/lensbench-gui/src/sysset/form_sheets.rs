//! 系の設定の視野・波長の表（中身は [`lensbench_gui_model::sys_fields`]）を、表の部品に渡す形にする

use egui::Ui;
use lensbench_gui_base::sheet::Sheet;
use lensbench_gui_kit::widgets::sheet::SheetUi;
use lensbench_gui_model::state_table::SysQ;
use lensbench_gui_model::sys_fields::{FieldSheet, WaveSheet};

use crate::state_table::mark;

/// 視野の表に、セルの右クリックの欄を足した物（表の部品に渡す）
pub(super) struct FieldUi<'a>(pub FieldSheet<'a>);

impl SheetUi for FieldUi<'_> {
    fn sheet(&self) -> &dyn Sheet {
        &self.0
    }
    fn sheet_mut(&mut self) -> &mut dyn Sheet {
        &mut self.0
    }
    fn cell_menu(&self, ui: &mut Ui, row: usize, col: usize) {
        let q = match col {
            0 => SysQ::FieldX(row),
            1 => SysQ::FieldY(row),
            2 => SysQ::FieldW(row),
            _ => return,
        };
        mark::menu(ui, q);
    }
}

/// 波長の表に、セルの右クリックの欄を足した物（表の部品に渡す）
pub(super) struct WaveUi<'a>(pub WaveSheet<'a>);

impl SheetUi for WaveUi<'_> {
    fn sheet(&self) -> &dyn Sheet {
        &self.0
    }
    fn sheet_mut(&mut self) -> &mut dyn Sheet {
        &mut self.0
    }
    fn cell_menu(&self, ui: &mut Ui, row: usize, col: usize) {
        mark::menu(
            ui,
            match col {
                0 => SysQ::Wave(row),
                1 => SysQ::WaveW(row),
                _ => SysQ::Primary,
            },
        );
    }
}
