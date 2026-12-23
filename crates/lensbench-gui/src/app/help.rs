//! ヘルプの窓（キーの一覧など。app.rs から分けた）

use super::*;

impl Core {
    pub(super) fn help_window(&mut self, ctx: &egui::Context) {
        let mut open = self.help_open;
        // 画面の中央に、高さは画面の 8 割まで（上の帯に重ねず、下が切れない。中はスクロール）
        let screen = ctx.content_rect();
        egui::Window::new(tr("Keyboard shortcuts"))
            .open(&mut open)
            .default_width(460.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(screen.center())
            .max_height(screen.height() * 0.8)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("keys").striped(true).show(ui, |ui| {
                    for (k, v) in [
                        ("Ctrl+K", tr("Command palette (find actions, analyses, panels and workspaces by name)")),
                        ("Ctrl+N", tr("New (clear the combination)")),
                        ("Ctrl+O", tr("Open a system file")),
                        ("F5", tr("Recompute all open analyses")),
                        ("F9", tr("Run the calculation in the Run panel (press again to stop)")),
                        ("Ctrl+R", tr("Reload the system (discard changed values)")),
                        ("Ctrl+Z", tr("Undo a system change (up to 100 steps; inside a text box, its text)")),
                        ("Ctrl+Y / Ctrl+Shift+Z", tr("Redo the undone change")),
                        ("Ctrl+W", tr("Close this document (in a separate window: put it back in the main window)")),
                        ("Ctrl+Shift+W", tr("Close all documents")),
                        ("Ctrl+Tab", tr("Next panel (Shift for previous)")),
                        ("F6 / Shift+F6", tr("Next / previous area")),
                        ("F8", tr("In a small window: layout, layout and results side by side, results")),
                        ("Alt+Enter", tr("Properties of the selected item (in a small window, again to go back)")),
                        ("F11", tr("Only the figure (again or Esc to restore)")),
                        ("Tab / Shift+Tab", tr("Move between fields and buttons in a panel")),
                        ("Enter / Space", tr("Press a button / select")),
                        ("↑ ↓", tr("Step a number field (parameters and analysis settings recompute right away)")),
                        ("Ctrl+A", tr("Next state of the combination (Shift: previous). In the Lens Data table, selects all rows")),
                        ("Enter", tr("Analysis settings: recompute with the typed value")),
                        (tr("Letters"), tr("Analysis list: type to filter (Enter picks the first match)")),
                        ("F1", tr("This list")),
                        ("Esc", tr("Close the palette or a window")),
                    ] {
                        ui.label(RichText::new(k).monospace().strong());
                        ui.label(v);
                        ui.end_row();
                    }
                });
                for (title, keys) in [
                    (
                        tr("Lens Data"),
                        vec![
                            ("← → ↑ ↓ / Tab", tr("Move between cells (Shift+↑ ↓ / Shift+click select a row range)")),
                            ("Enter / F2", tr("Edit (typing also starts editing). Enter commits, Esc cancels")),
                            ("Insert", tr("Insert a surface before the current one")),
                            ("Alt+Insert", tr("Insert a surface after the current one")),
                            ("Alt+drag / Alt+↑ ↓ / PageUp PageDown", tr("Change a number (Alt+↑ ↓: 0.1, Shift 1, Ctrl 0.01; PageUp/PageDown ×10)")),
                            ("Delete", tr("Delete the selected surfaces")),
                            ("Ctrl+C", tr("Copy selected rows as tab-separated text")),
                            ("Ctrl+V", tr("Paste over cells from the current one")),
                            ("Ctrl+Shift+V", tr("Insert as many surfaces as copied rows and paste")),
                            ("Shift+F10", tr("Right-click menu")),
                            ("Ctrl+L", tr("Lock a block")),
                            ("Ctrl+D", tr("Duplicate the surface or the folded block")),
                            ("Enter / Ctrl+Enter", tr("Open / fold a block in the Blocks view")),
                        ],
                    ),
                    (
                        tr("Tables (optimization, tolerance, swap, zoom, states, fields, wavelengths, coating curves)"),
                        vec![
                            ("← → ↑ ↓ / Tab", tr("Move between cells (dragging, Shift+arrows or Shift+click select a range)")),
                            ("Ctrl+A", tr("Select the whole table (row numbers and column headings select whole rows and columns)")),
                            ("Enter / F2", tr("Edit (typing also starts editing). Enter commits, Esc cancels")),
                            (tr("Typing"), tr("A cell with choices completes what you type with the first choice that starts with it (Backspace keeps only what you typed)")),
                            ("Alt+drag / Alt+↑ ↓ / PageUp PageDown", tr("Change a number (also the grip at the right of the cell). Alt+↑ ↓: 0.1, Shift 1, Ctrl 0.01; PageUp/PageDown ×10")),
                            ("Insert", tr("Insert a row")),
                            ("Ctrl+D", tr("Duplicate the selected rows below them")),
                            ("Ctrl+Shift+↑ ↓", tr("Move the selected rows up / down")),
                            (tr("Drag a row number / heading"), tr("Move the rows / the column (state columns of the States table)")),
                            (tr("Empty last row"), tr("Type or pick a value in its first cell to add a row")),
                            ("Ctrl+Delete", tr("Delete the selected rows")),
                            ("Delete", tr("Clear the selected cells")),
                            ("Ctrl+C / Ctrl+V", tr("Copy / paste as tab-separated text (a single value pasted on a range fills it)")),
                        ],
                    ),
                    (
                        tr("Layout figure (combination)"),
                        vec![
                            ("[ ]", tr("Select the previous / next element")),
                            ("← →", tr("Move along the axis (the selected gap if a dimension is selected): 0.1, Shift 1, Ctrl 0.01")),
                            (tr("Dimension"), tr("Type a number to edit the selected dimension, drag its number to change it (Alt+drag on the line too), PageUp/PageDown ×10")),
                            ("↑ ↓", tr("Decenter (Shift: tilt)")),
                            ("R", tr("Reverse")),
                            ("F", tr("Flip the splitting surface of the BS")),
                            ("Ctrl+L", tr("Lock")),
                            ("Delete", tr("Remove (Ctrl+Z to undo)")),
                            ("Esc", tr("Deselect")),
                        ],
                    ),
                    (
                        tr("Tree in the structure area"),
                        vec![
                            ("↑ ↓ / PageUp PageDown / Home End", tr("Move between rows (elements, groups, beams and parts are selected on the way)")),
                            ("← →", tr("Collapse / open, or go to the parent / first child")),
                            ("Enter", tr("Show the surfaces, compute the state or beam")),
                            ("Alt+↑ ↓", tr("Swap with the previous / next element")),
                            ("Ctrl+D", tr("Duplicate right after the element")),
                            ("Ctrl+L / R / Delete / Esc", tr("Lock, reverse, remove, deselect as in the figure")),
                            ("Shift+F10", tr("Right-click menu")),
                        ],
                    ),
                ] {
                    ui.separator();
                    ui.strong(title);
                    egui::Grid::new(("keys", title)).striped(true).show(ui, |ui| {
                        for (k, v) in keys {
                            ui.label(RichText::new(k).monospace().strong());
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                }
                ui.separator();
                ui.label(
                    RichText::new(tr("Drag a tab to reorder, split or float panels. Right-click a tab to move it to a separate window (another monitor).")).small(),
                );
                });
            });
        self.help_open = open;
    }
}
