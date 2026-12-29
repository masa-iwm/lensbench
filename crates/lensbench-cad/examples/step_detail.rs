//! STEP を詳しい形（三角形）にして、三角形の数と、除いた面があればその数か、誤りを出す（壊した STEP の総当たりの道具が呼ぶ）。
//! `cargo run --profile ci -p lensbench-cad --example step_detail -- <STEP> [保持径 mm]`
#[cfg(all(feature = "mesh", not(lensbench_no_mesh)))]
fn main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: step_detail <STEP> [hold mm]");
        return std::process::ExitCode::from(2);
    };
    let hold = args.next().and_then(|h| h.parse().ok());
    let text = match std::fs::read(&path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => {
            eprintln!("{path}: {e}");
            return std::process::ExitCode::from(2);
        }
    };
    match lensbench_cad::detail::detail_of_step(&text, hold, None) {
        Ok(d) if d.missing > 0 => {
            println!("ok {} tris, {} faces left out", d.tris.len(), d.missing)
        }
        Ok(d) => println!("ok {} tris", d.tris.len()),
        Err(e) => println!("err {e}"),
    }
    std::process::ExitCode::SUCCESS
}

/// 詳しい形を組まないビルド（feature `mesh` なし・`--cfg lensbench_no_mesh`）
#[cfg(not(all(feature = "mesh", not(lensbench_no_mesh))))]
fn main() -> std::process::ExitCode {
    eprintln!("step_detail needs the feature `mesh` (built without it)");
    std::process::ExitCode::from(2)
}
