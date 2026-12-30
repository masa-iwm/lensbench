//! 熱の構成を作るコマンド（make-thermal、[`lensbench_core::thermal`]）

use super::*;

// `make-thermal` の引数と説明（main.rs を大きくしないようここに置く）
/// Make thermal states (OpticStudio's Make Thermal)
///
/// State 1 is the system as it is, and one state is added for each temperature of --temps with the temperature, pressure, curvatures, thicknesses, aspheric coefficients and sizes expanded by the TCE of the glasses and of the air spaces (the TCE column of the surface). Writes the system with the state table to --out (.json or .zmx)
#[derive(clap::Args)]
pub(crate) struct MakeThermalArgs {
    #[command(flatten)]
    pub(crate) c: Common,
    /// Temperatures of the added states [°C] (comma-separated)
    #[arg(
        long,
        value_delimiter = ',',
        required = true,
        allow_hyphen_values = true
    )]
    temps: Vec<f64>,
    /// Pressures of the added states [atm] (comma-separated, as many as the temperatures; the system pressure if omitted)
    #[arg(long, value_delimiter = ',')]
    pressures: Vec<f64>,
    /// Linear expansion coefficient of the housing that sets the air spaces [1e-6/°C] (about 23.6 for aluminum; spaces with a coefficient of their own keep it; if omitted, the housing does not expand)
    #[arg(long, value_name = "TCE", allow_hyphen_values = true)]
    housing_tce: Option<f64>,
    /// File to write (.json or .zmx)
    #[arg(long, short)]
    pub(crate) out: PathBuf,
}

/// 今の構成を構成 1 にして熱の構成を作り、--out に書く
pub(crate) fn make_thermal(a: &MakeThermalArgs) -> Result<Value, AppError> {
    let s = load(&a.c)?;
    let spec = lensbench_core::thermal::ThermalSpec {
        temps: a.temps.clone(),
        pressures: a.pressures.clone(),
        housing_tce: a.housing_tce,
    };
    let th = lensbench_core::thermal::make_thermal(&s, s.configs().map_or(1, |x| x.active), &spec)?;
    for w in &th.warnings {
        eprintln!("{}", lensbench_core::i18n::warning(w));
    }
    let out = &a.out;
    out_file::write_system(out, &th.system, &[])?;
    Ok(json!({
        "written": out.display().to_string(),
        "configs": th.system.configs().map_or(1, |x| x.n),
        "warnings": th.warnings,
    }))
}
