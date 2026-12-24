//! カタログのフォルダの並び

use std::path::{Path, PathBuf};

/// フォルダのパスを決まった書き方に（区切りを OS のものにそろえ、末尾の区切りと途中の `.` を除く）。Windows では
/// `C:\a/b` と `C:\a\b` のように同じフォルダの書き方がいくつもあり、一覧の控えは並びの文字で引くので、設定には
/// この形で入れる
fn tidy(d: &str) -> String {
    Path::new(d)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned()
}

/// フォルダの並びに d を足す（同じフォルダがあれば足さない）。足したか
pub fn add_dir(dirs: &mut Vec<String>, d: &str) -> bool {
    let d = tidy(d);
    let new = !dirs.iter().any(|x| tidy(x) == d);
    if new {
        dirs.push(d);
    }
    new
}

/// 読んだ設定のフォルダの並びを決まった書き方にし、重なりを除く（順は前のものを残す）
pub fn tidy_dirs(dirs: &mut Vec<String>) {
    for d in std::mem::take(dirs) {
        add_dir(dirs, &d);
    }
}
