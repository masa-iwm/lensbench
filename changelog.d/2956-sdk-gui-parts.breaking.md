- **拡張の SDK から egui の再輸出を外した**: GUI の見せ方（`Analysis`・`ObjectArg`・`Detector`・`GuiExtensions`）は画面のツールキットに
  依らなくなり、`lensbench_sdk::gui::egui` は無くなった（使う口が残っていなかったため）。移し方は「変更点」の Rust の API
