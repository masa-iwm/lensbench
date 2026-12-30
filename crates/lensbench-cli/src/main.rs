//! lensbench のコマンドライン。視野・波長の番号は OpticStudio と同じく 1 始まり。
//!
//! 引数の解釈・文字の出力を持ち、解析・系の読み方・serve の場と要求を運ぶ道（TCP・パイプ、[`lensbench_engine::serve`]）は lensbench-engine。
//! 実行ファイルの入口は `src/bin/lensbench.rs` で、[`main`] を呼ぶだけ（非公開版などは拡張の解析を
//! [`lensbench_engine::register`] してから呼ぶ）。
#![allow(clippy::unwrap_used, clippy::panic)] // 入口の exe（計算の中身のクレートは検査の内）

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use lensbench_core::{coating, glass, System};
use lensbench_export::{d2, mesh, scene};
use lensbench_formats::zmx;
use serde_json::{json, Value};

mod analysis_cmd;
mod error;
mod help_json;
mod merge_cmd;
mod motion_cmd;
mod movie_cmd;
mod out_file;
mod progress;
mod report_cmd;
mod table_cmd;
mod text_out;
mod thermal_cmd;
pub(crate) use error::AppError;
mod coat_cmd;
use coat_cmd::{coat_compact, coat_design, coat_from_layers, coat_kinks, coat_model, coatings};
#[cfg(not(target_arch = "wasm32"))]
use lensbench_cad::{self as cad, coat_remote};
mod config_sel;
pub mod ext;
mod run;
mod serve;
/// 試験用の口（結合試験 tests/ から中の関数を呼ぶ。利用者向けの API ではない）
#[doc(hidden)]
pub mod testing;
mod watch;
mod zmx_merit;
pub(crate) use config_sel::{overlay_systems, ConfigSel};

use lensbench_engine::layout::{self, Draw, Pick, RaySel, View};
use lensbench_engine::load::{coat_interfaces, plugins_json, save_value, AutoCoat, CoatInterfaces};
use lensbench_engine::{builtin_plugins, provenance};

/// レイアウトの書き出しの既定値（serve の layout_export と同じ）
static D2: std::sync::LazyLock<d2::Options2D> = std::sync::LazyLock::new(d2::Options2D::default);
static D3: std::sync::LazyLock<mesh::Options3D> =
    std::sync::LazyLock::new(mesh::Options3D::default);
mod clap_ja;
mod glass_dirs;
mod optimize_cmd;
mod search_cmd;
mod version;

#[derive(Parser)]
#[command(name = "lensbench", version = lensbench_core::VERSION, about = "Sequential ray tracing and analysis")]
struct Cli {
    /// Number of threads for tracing and analysis (1 runs serially; if omitted, LENSBENCH_THREADS, otherwise RAYON_NUM_THREADS on all cores). Results do not depend on the thread count
    #[arg(long, global = true)]
    threads: Option<usize>,
    /// Trace every pupil sample of the FFT PSF, encircled energy, line spread and image simulation instead of interpolating the OPD from a coarse grid (for verification; the interpolation differs by at most 1e-6 waves at the cell midpoints)
    #[arg(long, global = true)]
    exact_pupil: bool,
    /// Memory the analyses may use: bytes, a size such as 8G or 512M, or a percentage of the physical memory such as 50% (if omitted, LENSBENCH_MAX_MEMORY, otherwise half of the physical memory). An analysis whose arrays would exceed it fails with the code resource.memory, and sweeps run fewer points at a time
    #[arg(long = "max-memory", global = true, value_name = "SIZE", value_parser = parse_max_memory)]
    max_memory: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

/// `--max-memory` の値を確かめる（[`lensbench_core::mem::parse`] の形。値はそのまま持ち、run は Python に渡す）
fn parse_max_memory(s: &str) -> Result<String, String> {
    lensbench_core::mem::parse(s).map(|_| s.to_string())
}

/// 系を読む解析の共通の引数（拡張のサブコマンドも `#[command(flatten)]` で使う、[`ext`]）
#[derive(Args, Clone)]
pub struct Common {
    /// A .zmx file, or a project file (.json) built from blocks
    pub file: PathBuf,
    /// Folders to search for glass catalogs (more than one allowed; LENSBENCH_GLASSCAT is also used)
    #[arg(long = "glass-dir")]
    pub glass_dir: Vec<PathBuf>,
    /// Lens catalogs for the catalog lenses ("vendor", "part") of a project file (.zmx files, or folders of .zmx; the folder name is the maker and the file name is the part number; more than one allowed)
    #[arg(long = "lens-catalog")]
    pub lens_catalog: Vec<PathBuf>,
    /// Multi-configuration number (from 1)
    #[arg(long, default_value_t = 1)]
    pub cfg: usize,
    /// State name of a project file (.json) (like a multi-configuration)
    #[arg(long)]
    pub state: Option<String>,
    /// Beam splitter path of a project file (T and R in the order the BSs are passed, e.g. TR; if omitted, the project's path and each BS's arm)
    #[arg(long = "beam-path")]
    pub path: Option<String>,
    /// Position of a motion, NAME=VALUE (more than one allowed). NAME is a motion of the project file (zoom=50, focus=inf), or iris. iris=5.6 stops the system down to F/5.6 and works with every system: the lenses keep the size they have with the iris open, and an F-number brighter than fully open stays open. The F-number is the image-space one (focal length / entrance pupil diameter), or the paraxial working one for a system whose aperture is a working F-number, an object-space NA or a cone angle. The file is not changed
    #[arg(long = "at", value_name = "NAME=VALUE")]
    pub at: Vec<lensbench_project::motions::MotionPos>,
    /// Output JSON
    #[arg(long)]
    pub json: bool,
    /// File to write the result to (csv, json or npz by extension)
    #[arg(long)]
    pub save: Option<PathBuf>,
    /// Stop with an error when a ZPL macro solve of a .zmx can't be solved (by default the value is the same as OpticStudio's and a warning is shown)
    #[arg(long = "strict-macros")]
    pub strict_macros: bool,
}

impl Common {
    /// 系の読み方
    pub fn spec(&self) -> lensbench_engine::SysSpec {
        lensbench_engine::SysSpec {
            file: self.file.clone(),
            glass_dir: self.glass_dir.clone(),
            lens_catalog: self.lens_catalog.clone(),
            cfg: self.cfg,
            state: self.state.clone(),
            path: self.path.clone(),
            at: self.at.clone(),
            strict_macros: self.strict_macros,
            ..Default::default()
        }
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Write the system
    ///
    /// A .json extension writes a system file (the complete lensbench format), .zmx writes .zmx. Reads .zmx, projects and system files (with --state and --cfg applied). To .zmx, a project with two or more states and no --state is written with every state as a configuration
    Convert {
        #[command(flatten)]
        c: Common,
        /// File to write (.json or .zmx)
        #[arg(long, short)]
        out: PathBuf,
    },
    MakeThermal(thermal_cmd::MakeThermalArgs),
    MergeStates(merge_cmd::MergeStatesArgs),
    FromTable(table_cmd::FromTableArgs),
    /// Write the system to .zmx (an expanded project, etc.)
    ///
    /// A project with two or more states is written with every state as a configuration (--state writes only that one). With --beam-paths, --states, --beams or --cfgs, put one configuration per item into a multi-configuration .zmx. Values that differ go into the multi-configuration table (THIC, CRVT, APER, YFIE, etc.); if the surfaces themselves differ (BS paths, etc.), each configuration ignores the surfaces of the others with IGNR
    Zmx {
        #[command(flatten)]
        c: Common,
        #[command(flatten)]
        sel: ConfigSel,
        /// .zmx to write
        #[arg(long, short)]
        out: PathBuf,
    },
    /// Read a multi-configuration .zmx whose configurations are the arms of a cube BS as a project with a BS and beams
    ///
    /// Each configuration goes into the cube, out through one arm to a mirror, back along the same surfaces (written out in the .zmx) and out of the cube (the form `zmx --beam-paths` writes, or one with the arms ignored per configuration). The arms become BS branches ending in a mirror that sends the light back, and configuration k becomes beam C<k> (state "Config k")
    ZmxBeams {
        #[command(flatten)]
        c: Common,
        /// .zmx configurations (from 1, comma-separated, all for every one)
        #[arg(long, default_value = "all")]
        cfgs: String,
        /// Project file to write (.json)
        #[arg(long, short)]
        out: PathBuf,
    },
    /// Optimize variables with damped least squares (DLS)
    ///
    /// The merit function is the RMS spot or RMS wavefront over all fields (field weights) and wavelengths, plus the terms of --term and --terms. --out writes the optimized system to a .json system file or a .zmx
    ///
    /// The settings start from the --spec file, or else design.optimize of a project (what the GUI saves); the options given on the command line override them (--var replaces the variables, --term and --terms add terms)
    Optimize(Box<optimize_cmd::OptimizeArgs>),
    /// Monte Carlo tolerance simulation
    ///
    /// Perturb the system with per-lens tolerance sets (commercial by default; makers' tolerances for catalog lenses) and individual tolerances, re-adjust the compensators, and give the distribution and sensitivity of the merit function (RMS wavefront, spot, MTF, etc.). Settings are JSON (tolerance settings in the docs; the --spec file and --set overrides)
    Tolerance {
        #[command(flatten)]
        c: Common,
        /// Settings JSON file (default: design.tolerance of the project)
        #[arg(long)]
        spec: Option<PathBuf>,
        /// Settings override (a JSON object, e.g. '{"preset":"precision","compensators":["9.t"]}'). More than one allowed
        #[arg(long = "set")]
        set: Vec<String>,
        /// Number of trials (takes precedence over trials in the settings)
        #[arg(long)]
        trials: Option<usize>,
        /// Random seed (takes precedence over seed in the settings)
        #[arg(long)]
        seed: Option<u64>,
        /// File to write the system of the trial with the worst merit (after compensation) to. .json writes a system file (index tolerances included), .zmx writes .zmx (index and dispersion shifts can't be written to .zmx)
        #[arg(long, short)]
        out: Option<PathBuf>,
        /// CSV file to write the compensators of each trial to (with the merit and the size of the x and y tilt pair [arcmin])
        #[arg(long = "comp-csv")]
        comp_csv: Option<PathBuf>,
        /// JSONL file to write each evaluation (sensitivity and trials) to as it finishes. If the file is from the same calculation, continue from it (only the missing evaluations run; more --trials can be added)
        #[arg(long)]
        results: Option<PathBuf>,
        /// With --results, start over instead of continuing from the file
        #[arg(long = "no-resume")]
        no_resume: bool,
        #[command(flatten)]
        zmx: zmx_merit::TolZmxArgs,
    },
    /// Zoom trajectory
    ///
    /// Solve the group positions (--var) for each state (the project's states or the .zmx configurations). The merit is the image RMS (all fields, all wavelengths) and the --efl and --pmag targets. --steps follows the path between states by continuation
    Zoom(Box<search_cmd::ZoomArgs>),
    Motion(Box<motion_cmd::MotionArgs>),
    FocusCurve(Box<motion_cmd::FocusCurveArgs>),
    /// Catalog lens swap
    ///
    /// Run the combinations that replace the --spec slots (lens blocks) with candidates in parallel, optimize the variables (spacings, etc.) for each, and sort them by merit
    Swap(Box<search_cmd::SwapArgs>),
    /// Save a lens or block to a user catalog (JSON) (the file is created if missing)
    CatalogAdd {
        /// User catalog file
        catalog: PathBuf,
        /// Item name
        #[arg(long)]
        name: String,
        /// A .zmx or project file to take the lens from (with --lens), or a project file (with --block)
        #[arg(long)]
        from: PathBuf,
        /// Lens number (from 1, counting only lenses; the .zmx or project split in lens mode)
        #[arg(long)]
        lens: Option<usize>,
        /// Project block ids (two give the range between them in the top-level list; surface table changes in the blocks' surface_edits are baked in)
        #[arg(long, num_args = 1)]
        block: Vec<String>,
        /// Folders to search for glass catalogs (more than one allowed)
        #[arg(long = "glass-dir")]
        glass_dir: Vec<PathBuf>,
        /// Lens catalogs to search for the project's catalog lenses (same as info, etc.)
        #[arg(long = "lens-catalog")]
        lens_catalog: Vec<PathBuf>,
        /// .zmx multi-configuration number
        #[arg(long, default_value_t = 1)]
        cfg: usize,
        /// Description of the item
        #[arg(long, default_value = "")]
        description: String,
        /// Replace an item of the same name
        #[arg(long)]
        replace: bool,
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// Search catalog items
    ///
    /// Filter the items of lens catalogs (ZMF, .zmx, lensbench .json) by kind, maker, words and specs. Specs are the items' `specs` in .json plus those added by `overlay` and `url_template` in a .json of the same maker (efl, diameter and thickness can also be compared with the listed values)
    CatalogSearch {
        /// Lens catalogs (files or folders, more than one allowed)
        #[arg(required = true)]
        lens_catalog: Vec<PathBuf>,
        /// Folders to search for glass catalogs (used to find lens focal lengths)
        #[arg(long = "glass-dir")]
        glass_dir: Vec<PathBuf>,
        /// Item kinds (lens, mirror, splitter, polarizer, waveplate, window, filter, prism, camera, source, other; more than one allowed)
        #[arg(long, num_args = 1)]
        kind: Vec<String>,
        /// Maker (contains; case, spaces and symbols are ignored)
        #[arg(long, default_value = "")]
        vendor: String,
        /// Words in the part number, description, tags or specs (separated by spaces, all must be present)
        #[arg(long, default_value = "")]
        text: String,
        /// Spec conditions (more than one allowed, all must hold): `name` (present), `name=value` (numbers equal, range specs contain, strings contain), `name=a..b`, `name>=value`, `<=`, `>`, `<` (range specs by overlap). For cameras also `qe@<nm>` (the QE at that wavelength from the QE curve, a single-point QE only at its wavelength; `qe_r@`, `qe_g@`, `qe_b@` for color). E.g. `wavelength_nm=633`, `extinction_ratio>=1000`, `qe@633>0.5`
        #[arg(long, num_args = 1)]
        spec: Vec<String>,
        /// Only mechanical parts (tubes, mounts, cage plates) that hold an element of diameter [mm]: holding diameter at least the diameter and no more than 0.25 mm larger
        #[arg(long)]
        fits: Option<f64>,
        /// List the specs with fixed names
        #[arg(long)]
        list_specs: bool,
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// Measure an item's STEP (.step, .stp)
    ///
    /// Thickness and diameter; glass and frame (`frame`) for mounted items; mechanical parts without glass (tubes, cage plates, mounts) as a whole frame (`mech`; `frame` with the bore, length, outer diameter, threads, rod spacing and the element held)
    CatalogStep {
        /// STEP files to measure (.step, .stp)
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Diameter of the element the part holds [mm], as a hint for the optical axis. If the bores on the axis of the largest circle have none from 0.5 mm below to 2.6 mm above it, measure again on a fitting bore wall parallel to that axis with its center inside that circle (nearest the axis first), or, if none fits, on one perpendicular to that axis passing within its radius (a holder on a post, also tried when every bore on that axis is thinner than 0.8 times the element), then on a fitting bore wall parallel to that axis outside that circle (the largest circle belongs to another part such as an adjuster), and if no axis has one, on the axis of the largest circle the outer surface of retaining rings or a cell, a bore wall drawn as a B-spline, or bumps locating the edge of the element, and take the held diameter from the fitting bores. With the hint the part is a holder, so separate coaxial solids without a bore (knobs, screws, sample optics) are not read as glass. A filter wheel drawn with its housing (a solid with three or more evenly spaced bores fitting the element around the axis of the largest circle, and a parallel bore at the same distance in another solid) is measured on the axis of that housing bore, with the wheel turned so that its nearest bore lies on it. A bore fitting the element whose axis is at most 0.5 mm off the axis of the largest circle (a pocket shifted toward the set screw) is read on that axis when the parallel bore would change the outer diameter
        #[arg(long)]
        hold: Option<f64>,
        /// Measure as a part folding the optical axis (a 45° or right-angle mount; needs --hold): the bore fitting the element is oblique, and two bore axes mirrored about it (entering and exiting) meet on its axis. The frame has `fold` (the exit tube), or `incidence` for a mount with the element's face exposed and the body behind it; an error if no such form is found
        #[arg(long, requires = "hold")]
        fold: bool,
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// Fetch one detailed STEP of an item from its official source (the item's `cad.step`) and put it in the cache
    ///
    /// From the second time the cache is used. The fetched STEP is measured like catalog-step and differences from the catalog's simple outline (`mech` length, outer diameter and shape) are shown
    CadStep {
        /// User catalog
        #[arg(long)]
        catalog: PathBuf,
        /// Name of the item
        #[arg(long)]
        item: String,
        /// Cache folder (if omitted, the environment variable LENSBENCH_CAD_CACHE, otherwise lensbench/cad in the OS settings location)
        #[arg(long)]
        cache: Option<PathBuf>,
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// List the items of a user catalog
    CatalogList {
        /// User catalog file
        catalog: PathBuf,
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// List the coatings of the surfaces
    ///
    /// Interfaces (coating|medium before|medium after) of all configurations and how they are handled. Also shows the interfaces that need a measured table (encrypted coatings, etc.)
    Coatings(coat_cmd::CoatingsArgs),
    /// Find the kinks along wavelength (nodes of the dispersion tables of the coating materials) from measured tables (LBCT)
    ///
    /// Measure the wavelength grid about 4 times finer than the grid chosen from the coating thickness
    // 保守の道具は一覧の最後に
    #[command(display_order = 900)]
    CoatKinks {
        /// Measured tables (LBCT format, more than one allowed)
        tables: Vec<PathBuf>,
        /// KEYs to check (can be given more than once; by default the transmission from air and the mirror KEYs; on the glass side the residual is large at high β and detection is weak)
        #[arg(long)]
        key: Vec<String>,
        /// Smallest score to take as a kink candidate (how many times the median residual of a smooth fit). Lower finds weaker kinks
        #[arg(long, default_value_t = 100.0)]
        min_score: f64,
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// Write the layout (section or 3D) and rays
    ///
    /// The format is chosen by the --out extension: 2D svg, png or dxf; 3D gltf, glb, obj or stl; step (stp) for CAD
    Layout {
        #[command(flatten)]
        c: Common,
        #[command(flatten)]
        l: Box<LayoutArgs>,
        /// Files to write (more than one allowed)
        #[arg(long, short, required = true)]
        out: Vec<PathBuf>,
        /// 2D projection plane (yz or xz)
        #[arg(long, default_value = "yz")]
        plane: d2::Plane,
        /// PNG and GIF width [px]
        #[arg(long, default_value_t = D2.width)]
        width: u32,
        /// Number of divisions around (3D) and of surface lines (2D)
        #[arg(long, default_value_t = D2.segments)]
        segments: usize,
        /// Number of radial divisions (3D)
        #[arg(long, default_value_t = D3.rings)]
        rings: usize,
        /// Radius of the ray tubes [mm] (3D; for STL, 0.1% of the scene size if omitted)
        #[arg(long)]
        tube: Option<f64>,
        /// Draw mechanical parts with the detailed shape of their fetched STEP (3D glTF, OBJ, STL and STEP; parts with no STEP in the cache get the simple outline; fetch STEPs with lensbench cad-step)
        #[arg(long)]
        mech_detail: bool,
        /// Notes on the 2D drawing (svg, png, dxf): labels (block ids, catalog part numbers and mechanical part names with leader lines, projects only), dims (air spaces and total track as dimension lines), comma-separated, or all
        #[arg(long)]
        notes: Option<lensbench_engine::layout::NoteSel>,
        /// Text height of the notes [px] (for a 1600 px wide drawing)
        #[arg(long)]
        note_size: Option<f64>,
        /// Decimals of the dimensions
        #[arg(long)]
        note_digits: Option<usize>,
        /// Make a movie along this motion of the project, from one end of its table to the other: an animated GIF that plays there and back (gif), or numbered images (png: name_001.png, ...)
        #[arg(long)]
        motion: Option<String>,
        /// Number of frames from one end to the other (default 30)
        #[arg(long, requires = "motion")]
        frames: Option<usize>,
        /// Frames per second of the GIF (default 15)
        #[arg(long, requires = "motion")]
        fps: Option<f64>,
    },
    Report(Box<report_cmd::ReportArgs>),
    Drawing(Box<report_cmd::DrawingArgs>),
    /// Make an encrypted coating model (LBCM 2) from measured tables (LBCT) taken with a set of model glasses
    // 保守の道具は一覧の最後に
    #[command(display_order = 900)]
    CoatModel(coat_cmd::CoatModelArgs),
    /// Make a coating model (LBCM) smaller
    ///
    /// Write binary (LBCM 3: values packed as integers in steps of 1e-9, 1e-12 for mirrors; LBCM 4 when a model has ORDER or values over 1e8). Read the same as LBCM 2 (text)
    // 保守の道具は一覧の最後に
    #[command(display_order = 900)]
    CoatCompact {
        /// Original model (LBCM 2, 3 or 4)
        model: PathBuf,
        /// Model to write (LBCM 3 or 4)
        #[arg(long, short)]
        out: PathBuf,
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// Make a coating model (LBCM 4) from the layers of a coating in a coating file, without showing the layers
    ///
    /// Computes the characteristic matrices on a grid uniform in 1/λ and β², made finer until the coefficients between the grid points differ by less than --tol. For thick multilayers (tens to hundreds of layers) that the measured models can't hold
    // 保守の道具は一覧の最後に
    #[command(display_order = 900)]
    CoatFromLayers(coat_cmd::CoatFromLayersArgs),
    /// Fit a multilayer to a spectral curve (reflectance, transmittance) and write an approximate coating (`.lbcs`, the coating file format)
    ///
    /// The curves are CSV (columns wl_um or wl_nm, angle_deg, pol (s, p, avg), quantity (R, T), value or value_pct, weight; angle_deg, pol, quantity and weight default to 0, avg, R and 1). Put in a coating file folder, it is used by the coating name
    CoatDesign {
        /// Curve CSVs (more than one allowed)
        targets: Vec<PathBuf>,
        /// Coating name (the COAT name to write)
        #[arg(long)]
        name: String,
        /// Materials (repeated from the outside, e.g. MGF2,TA2O5): MATE of a coating file, or glasses of a glass catalog
        #[arg(long, value_delimiter = ',')]
        materials: Vec<String>,
        /// Substrate: an index, or a MATE or glass name of a coating file
        #[arg(long)]
        substrate: String,
        /// Coating files to search for materials (COATING.DAT format)
        #[arg(long = "coating-file")]
        coating_file: Option<PathBuf>,
        /// Folders to search for glass catalogs (more than one allowed)
        #[arg(long = "glass-dir")]
        glass_dir: Vec<PathBuf>,
        /// Numbers of layers to try (e.g. 1..12)
        #[arg(long, default_value = "1..12")]
        layers: String,
        /// Number of starting points per number of layers
        #[arg(long, default_value_t = 20)]
        starts: usize,
        /// Maximum layer thickness [µm]
        #[arg(long = "d-max", default_value_t = 0.6)]
        d_max: f64,
        /// Choose the fewest layers within (1 + slack) times the best RMS
        #[arg(long, default_value_t = 0.1)]
        slack: f64,
        /// Approximate coating to write (.lbcs)
        #[arg(long, short)]
        out: Option<PathBuf>,
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// Keep the system loaded and wait, repeating system changes and analyses over JSON-RPC from outside (127.0.0.1 only by default)
    ///
    /// Steps and format: docs/serve.md
    Serve(serve::ServeArgs),
    /// Watch the system file and run the analysis and write the result each time it changes
    ///
    /// Example: lensbench watch -- spot sys.zmx --json --save out.json
    Watch(watch::WatchArgs),
    /// Run a Python script without the GUI (starts an outside Python and passes glasses, coatings, thread count and output folder)
    ///
    /// Example: lensbench run --threads 4 --out result sweep.py -- --n 100. The exit code is the script's
    Run(Box<run::RunArgs>),
    /// List the bundled plugins (detectors, analyses) and describe their inputs and outputs
    Plugins(version::JsonFlag),
    /// Show the version and the build identity: commit, uncommitted changes, profile, target and rustc (for recording which build gave a result)
    Version(version::JsonFlag),
    /// Show the GPU that the Huygens PSF and MTF use with device auto (none means they compute on the CPU)
    Devices(version::JsonFlag),
    /// Check plugins and analysis parts against reference data
    ///
    /// Give a description (*.verify.json) or a folder containing them. Exit code 1 if any check fails
    Verify {
        /// Description file or folder (folders are searched all the way down for *.verify.json)
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Skip checks with ci: false (run only locally)
        #[arg(long)]
        ci: bool,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// 解析の登録簿の解析（[`analysis_cmd`]。clap の定義は [`cli_command`] が設定のスキーマから足す）
    #[command(skip)]
    Analysis(Box<analysis_cmd::AnalysisCmd>),
}

/// レイアウトの光線の選び方
#[derive(Args)]
struct LayoutArgs {
    /// Field numbers (from 1, comma-separated; all fields if omitted)
    #[arg(long)]
    fields: Option<String>,
    /// Wavelength numbers (from 1, comma-separated, all for every one; the primary wavelength if omitted)
    #[arg(long)]
    waves: Option<String>,
    /// Ray pattern (y, x, cross, grid, ring). If omitted, y for 2D, ring for 3D and STEP (the chief ray and the pupil edge)
    #[arg(long)]
    fan: Option<scene::Fan>,
    /// Number of rays (rays per direction for a fan or cross, the side for grid, the rays around for ring, plus the chief ray: n+1). If omitted, 7 for y, 12 for ring
    #[arg(long)]
    rays: Option<usize>,
    /// First surface to draw (if omitted, the object surface when a finite object is near, otherwise surface 1; for a far finite object the last part of the rays before surface 1 is drawn too)
    #[arg(long)]
    first: Option<usize>,
    /// Last surface to draw (the image surface if omitted)
    #[arg(long)]
    last: Option<usize>,
    /// Ray colors (field, wave, cfg; cfg is per overlaid configuration). If omitted, cfg when overlaying, otherwise field
    #[arg(long)]
    color: Option<d2::ColorBy>,
    /// 重ね描きする構成
    #[command(flatten)]
    sel: ConfigSel,
    /// Offset per configuration dx,dy,dz [mm] (configuration k is shifted k times; same as the OpticStudio layout offset; overlaid by default)
    #[arg(long, allow_hyphen_values = true)]
    offset: Option<String>,
    /// Unfold along the light path (lay the sections after mirrors and BSs along the extension of the axis before the fold; 2D output only)
    #[arg(long)]
    unfold: bool,
    /// Draw only the rays that reach the image surface: rays stopped on the way by an aperture, a mechanical part or a ray error are left out (their number is in hidden_rays_2d and hidden_rays_3d of the output)
    #[arg(long)]
    whole_rays: bool,
}

impl LayoutArgs {
    /// 光線の選び方（既定は serve の layout と同じ [`lensbench_engine::layout`]）
    fn ray_sel(&self) -> lensbench_core::Result<RaySel> {
        let pick = |v: &Option<String>, what: &str| {
            v.as_deref()
                .map(|x| x.parse::<Pick>().map_err(|e| format!("{what} {e}")))
                .transpose()
        };
        Ok(RaySel {
            fields: pick(&self.fields, "field")?,
            waves: pick(&self.waves, "wavelength")?,
            fan: self.fan,
            rays: self.rays,
            first: self.first,
            last: self.last,
            unfold: self.unfold,
            whole_rays: self.whole_rays,
        })
    }
}

fn load(c: &Common) -> Result<System, AppError> {
    Ok(lensbench_engine::load::load_file_noted(&c.spec())?)
}

/// カンマ区切りの数
fn parse_list(s: &str, what: &str) -> Result<Vec<f64>, AppError> {
    let v: Vec<f64> = s
        .split(',')
        .filter(|x| !x.trim().is_empty())
        .map(|x| {
            x.trim()
                .parse::<f64>()
                .map_err(|_| AppError::usage(format!("can't read the number of {what} ({x})")))
        })
        .collect::<Result<_, _>>()?;
    if v.is_empty() {
        return Err(AppError::usage(format!("{what} is empty")));
    }
    Ok(v)
}

/// 文字で出すときは長い表を省く（PSF・波面の格子など。--json・--save では全体）
fn brief(v: &Value) -> Value {
    /// 入れ子の配列も数えた要素の数
    fn leaves(v: &Value) -> usize {
        match v {
            Value::Array(a) => a.iter().map(leaves).sum::<usize>().max(1),
            _ => 1,
        }
    }
    match v {
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), brief(x))).collect()),
        Value::Array(a) if leaves(v) > 1000 => {
            json!(lensbench_core::i18n::tr(&format!(
                "({} rows, {} elements; use --json or --save for everything)",
                a.len(),
                leaves(v)
            )))
        }
        Value::Array(a) => Value::Array(a.iter().map(brief).collect()),
        _ => v.clone(),
    }
}

impl Cmd {
    /// 系のファイルを読む解析の共通の引数
    fn common_mut(&mut self) -> Option<&mut Common> {
        match self {
            Cmd::Optimize(a) => Some(&mut a.c),
            Cmd::Tolerance { c, .. } | Cmd::Convert { c, .. } | Cmd::Layout { c, .. } => Some(c),
            Cmd::Report(a) => Some(&mut a.c),
            Cmd::Drawing(a) => Some(&mut a.c),
            Cmd::Analysis(a) => Some(&mut a.c),
            _ => None,
        }
    }

    /// 文書と状態の値で回すコマンド（位置を当てた系の開口は文書に無いので、`--at` を受けない）
    fn refuse_position(&self) -> Result<(), AppError> {
        let (name, c) = match self {
            Cmd::Optimize(a) => ("optimize", &a.c),
            Cmd::Tolerance { c, .. } => ("tolerance", c),
            Cmd::Drawing(a) => ("drawing", &a.c),
            Cmd::MakeThermal(a) => ("make-thermal", &a.c),
            Cmd::ZmxBeams { c, .. } => ("zmx-beams", c),
            _ => return Ok(()),
        };
        match c.at.first() {
            Some(p) => Err(AppError::from(lensbench_core::Error::from(format!(
                "--at {p} can't be used with {name}: it works on the values in the file and its states"
            )))),
            None => Ok(()),
        }
    }

    /// 結果を書き出すファイル（登録簿の解析は自分の形で書くので除く）
    fn save(&self) -> Option<PathBuf> {
        match self {
            Cmd::Tolerance { c, .. } | Cmd::Layout { c, .. } => c.save.clone(),
            Cmd::Optimize(a) => a.c.save.clone(),
            Cmd::Zoom(a) => a.save.clone(),
            Cmd::Swap(a) => a.save.clone(),
            _ => None,
        }
    }
}

thread_local! {
    /// 一部が失敗したコマンド（上げ・取り・読みの一部の誤り）の説明。結果は出したうえで終了コード 1 にする
    static PARTIAL_FAILURE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// 一部が失敗したことを記す（[`PARTIAL_FAILURE`]。CLI は結果を出した後に終了コード 1、serve は結果の JSON の errors で）
fn partial_failure(msg: impl Into<String>) {
    PARTIAL_FAILURE.with(|x| *x.borrow_mut() = Some(msg.into()));
}

fn run(cli: Cli) -> Result<(), AppError> {
    match cli.cmd {
        Cmd::Serve(a) => Ok(serve::serve(a, cli.threads)?),
        Cmd::Watch(a) => watch::watch(a),
        Cmd::Verify { paths, ci, json } => verify(&paths, ci, json),
        cmd => {
            let (json_out, out) = execute(cmd)?;
            print_out(json_out, &out)?;
            match PARTIAL_FAILURE.with(|x| x.borrow_mut().take()) {
                Some(m) => Err(AppError::Failed(m)),
                None => Ok(()),
            }
        }
    }
}

/// 照合: 記述を回して表か JSON を出し、通らなければ誤り
fn verify(paths: &[PathBuf], ci: bool, json_out: bool) -> Result<(), AppError> {
    let opt = lensbench_verify::Options { ci_only: ci };
    let reps = lensbench_verify::run_paths(paths, &builtin_plugins(), &opt)?;
    if json_out {
        let v: Vec<Value> = reps.iter().map(|r| r.to_json()).collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({ "reports": v })).unwrap()
        );
    } else {
        for r in &reps {
            r.to_text().lines().for_each(text_out::say);
        }
    }
    let bad = reps.iter().filter(|r| !r.passed()).count();
    if reps.is_empty() {
        return Err("no verify description (*.verify.json) found".into());
    }
    if bad > 0 {
        return Err(format!("{bad} of {} checks fail", reps.len()).into());
    }
    Ok(())
}

/// 結果を標準出力に出す
fn print_out(json_out: bool, out: &Value) -> Result<(), AppError> {
    if out.is_null() {
        return Ok(());
    }
    let mut w = std::io::BufWriter::new(std::io::stdout().lock());
    let r = if json_out {
        text_out::print_json(&mut w, out)
    } else {
        text_out::print_text(&mut w, &brief(&text_out::tolerance_brief(out)), 0)
    };
    // 読み手が先に閉じた（`| head` など）ときは黙って終える
    match r.and_then(|_| w.flush()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(AppError::Output(format!(
            "the output can't be written: {e}"
        ))),
        _ => Ok(()),
    }
}

/// 解析のコマンドを 1 つ実行して結果を返す（--save があれば書き出す）。watch・ext::run_cli もこれを使う
fn execute(cmd: Cmd) -> Result<(bool, Value), AppError> {
    let e = AppError::from;
    cmd.refuse_position()?;
    cmd.check_outputs()?;
    let save = cmd.save();
    provenance::clear();
    PARTIAL_FAILURE.with(|x| *x.borrow_mut() = None);
    let (json_out, out): (bool, Value) = match cmd {
        Cmd::Serve(_) | Cmd::Watch(_) | Cmd::Run(_) => {
            return Err("serve, watch and run can't be nested".into())
        }
        // 記述の中のパス（基準データ・系）を serve の --root で確かめられないので、コマンドラインからだけ
        Cmd::Verify { .. } => return Err("verify is only available from the command line".into()),
        Cmd::Plugins(version::JsonFlag { json }) => {
            (json, help_json::localize_docs(plugins_json(), json))
        }
        Cmd::Version(version::JsonFlag { json }) => (json, version::build_info()),
        Cmd::Devices(version::JsonFlag { json }) => (
            json,
            serde_json::json!({
                "gpu_support": lensbench_analysis::huygens::GPU_SUPPORT,
                "gpu": lensbench_analysis::huygens::gpu_name(),
            }),
        ),
        Cmd::Analysis(a) => {
            let s = load(&a.c)?;
            let def = analyses()
                .get(&a.name)
                .cloned()
                .ok_or_else(|| format!("no analysis {}", a.name))?;
            let spec = a.c.spec();
            let src = lensbench_engine::source::FileSource::new(&spec, None);
            let cx = lensbench_analysis::Cx {
                system: &s,
                source: Some(&src),
            };
            // 長い解析は進み具合（視野 × 波長）を標準エラーの 1 行に出す（端末のときだけ）
            let run = || def.run_save(&cx, &a.params, a.c.save.as_deref());
            let (mut out, to_save) = progress::with_analysis(a.c.json, run).map_err(e)?;
            // 合わせた値が今の光源・カメラに合っていない・光束が玉より太いなら注意に（serve・Python と同じ文）
            lensbench_analysis::add_warnings(
                &mut out,
                &lensbench_engine::session::system_notes(&src, &s),
            );
            // 比べる相手: 同じ読み方・同じ設定で相手の系でも計算する（誤りなら書く前に止める）
            let other = analysis_cmd::run_other(&*def, &a, &out, load)?;
            if let (Some(p), Some(v)) = (&a.c.save, to_save.value(&out)) {
                save_value(p, v).map_err(AppError::io)?;
            }
            if let Some(p) = &a.plot {
                let o = other.as_ref().map(|(s, v, n)| (s, v, n.as_str()));
                analysis_cmd::write_plot(&*def, &s, &out, o, p)?;
            }
            // 注意は結果の warnings・notes にも入る。コマンドラインでは標準エラーにも出す（serve は serve_analyze を通る）
            let out = analysis_cmd::say_and_merge(out, other.as_ref(), def.axes());
            (a.c.json, out)
        }
        Cmd::Zoom(a) => (a.json, search_cmd::zoom(&a)?),
        Cmd::Motion(a) => (a.json, motion_cmd::motion(&a)?),
        Cmd::FocusCurve(a) => (a.json, motion_cmd::focus_curve(&a)?),
        Cmd::Swap(a) => (a.json, search_cmd::swap(&a)?),
        Cmd::Convert { c, out } => {
            let s = if out_file::is_zmx(&out) {
                config_sel::write_zmx(&c, &ConfigSel::default(), &out)?.1
            } else {
                let s = load(&c)?;
                out_file::write_system(&out, &s, &[])?;
                s
            };
            (
                c.json,
                json!({
                    "written": out.display().to_string(),
                    "lensbench": lensbench_core::VERSION,
                    "system_hash": lensbench_project::sysfile::system_hash(&s)?,
                }),
            )
        }
        Cmd::MakeThermal(a) => (a.c.json, thermal_cmd::make_thermal(&a)?),
        Cmd::MergeStates(a) => (a.json, merge_cmd::merge_states(&a)?),
        Cmd::FromTable(a) => (a.json, table_cmd::from_table(&a)?),
        Cmd::Zmx { c, sel, out } => {
            let (names, _) = config_sel::write_zmx(&c, &sel, &out)?;
            (
                c.json,
                json!({
                    "file": out.display().to_string(),
                    "configs": names,
                }),
            )
        }
        Cmd::ZmxBeams { c, cfgs, out } => {
            let sel = ConfigSel {
                cfgs: Some(cfgs),
                ..Default::default()
            };
            let systems = overlay_systems(&c, &sel)?;
            let v: Vec<System> = systems.iter().map(|x| x.1.clone()).collect();
            let env = lensbench_project::Env {
                step_files: None,
                base: out.parent().map(|x| x.to_path_buf()).unwrap_or_default(),
                glass_dirs: c.glass_dir.clone(),
                catalog: None,
            };
            let p = lensbench_project::zmx_beams(&v, &c.file.display().to_string(), &env)?;
            let txt = serde_json::to_string_pretty(&p).unwrap_or_default();
            std::fs::write(&out, txt + "\n").map_err(AppError::io_at(&out))?;
            (
                c.json,
                json!({
                    "written": out.display().to_string(),
                    "beams": p["beams"].as_array().map(|b| b.iter().map(|x| json!({"name": x["name"], "path": x["path"]})).collect::<Vec<_>>()),
                }),
            )
        }
        Cmd::Layout {
            c,
            l,
            out,
            plane,
            width,
            segments,
            rings,
            tube,
            mech_detail,
            notes,
            note_size,
            note_digits,
            motion,
            frames,
            fps,
        } => {
            let notes = notes.unwrap_or_default();
            if notes.any() && l.sel.overlay().any() {
                return Err(AppError::usage(
                    "--notes can't be used when configurations are overlaid",
                ));
            }
            lensbench_engine::layout::check_notes(note_size, note_digits)
                .map_err(AppError::Usage)?;
            let (systems, load_notes, det) =
                lensbench_engine::load::overlay_systems_detector(&c.spec(), &l.sel.overlay())?;
            for w in load_notes {
                eprintln!("{}", lensbench_core::i18n::warning(&w));
            }
            let offset = match &l.offset {
                None => [0.0; 3],
                Some(v) => {
                    layout::offset(&parse_list(v, "--offset")?).map_err(AppError::usage_of)?
                }
            };
            let draw = Draw {
                plane,
                color: l.color,
                width: Some(width),
                segments: Some(segments),
                rings: Some(rings),
                tube,
                mech_detail: mech_detail.then(lensbench_cad::detail::details),
                notes,
                note_size,
                note_digits,
            };
            let (mut o2, o3) = draw
                .options(l.sel.overlay().any())
                .map_err(AppError::usage_of)?;
            let rsel = l.ray_sel()?;
            // 像面の検出器のセンサの外形（重ね描きでは det が None で描かない）
            let mut sensor_notes = Vec::new();
            let sensor = lensbench_engine::layout::sensor(
                det.as_ref(),
                &c.spec().lens_catalog,
                &mut sensor_notes,
            );
            if let Some(n) = o2.notes.as_mut().filter(|_| notes.labels) {
                let spec = c.spec();
                let placed = lensbench_engine::defs::bom::placements(
                    &lensbench_engine::source::FileSource::new(&spec, None),
                )?;
                n.labels = lensbench_engine::layout::note_labels(&placed);
            }
            if let Some(m) = motion {
                let m = layout::Movie::new(m, frames, fps).map_err(AppError::Usage)?;
                if l.sel.overlay().any() {
                    return Err(AppError::usage(layout::MOVIE_OVERLAY));
                }
                let v = movie_cmd::movie(&c, &m, &rsel, plane, &out, &o2)?;
                return Ok((c.json, v));
            }
            // 拡張子を先に確かめ、2D 用と 3D 用の場面を要るものだけ作る
            let fmts = out
                .iter()
                .map(|p| {
                    lensbench_export::LayoutFormat::from_path(p).ok_or_else(|| {
                        AppError::usage(format!(
                            "{}: the extension must be svg, png, dxf, gltf, glb, obj, stl, step or stp",
                            p.display()
                        ))
                    })
                })
                .collect::<Result<Vec<_>, AppError>>()?;
            if l.unfold && fmts.iter().any(|f| !f.is_2d()) {
                return Err(AppError::usage("--unfold is only for 2D (svg, png, dxf)"));
            }
            let mut scenes: [Option<scene::Scene>; 2] = [None, None];
            for f in &fmts {
                let k = usize::from(!f.is_2d());
                if scenes[k].is_none() {
                    let mut parts = Vec::new();
                    // 重ね描きでは描き始める所をそろえる（物体面から描けない構成があれば全部面 1 の手前から）
                    let far = systems.iter().any(|x| scene::auto_first(&x.1) != 0);
                    let to = lensbench_engine::layout::placements(
                        &systems,
                        &l.sel.overlay(),
                        None,
                        c.spec().path.as_deref(),
                    );
                    for ((name, sy), to) in systems.iter().zip(&to) {
                        let view = match (f.is_2d(), plane) {
                            (false, _) => View::D3,
                            (true, d2::Plane::XZ) => View::XZ,
                            (true, d2::Plane::YZ) => View::YZ,
                        };
                        let mut so = rsel.options(sy, view).map_err(e)?;
                        so.far = far;
                        so.sensor = sensor.clone();
                        let mut sc = scene::build(sy, &so).map_err(|x| {
                            if name.is_empty() {
                                e(x)
                            } else {
                                AppError::Core(x.at(name))
                            }
                        })?;
                        if let Some(f) = to {
                            sc.place(f);
                        }
                        parts.push((name.clone(), sc));
                    }
                    scenes[k] = Some(scene::overlay(parts, offset).map_err(e)?);
                }
            }
            let mut written = Vec::new();
            for (p, f) in out.iter().zip(&fmts) {
                let sc = scenes[usize::from(!f.is_2d())].as_ref().unwrap();
                let w = lensbench_export::write_layout(p, sc, &o2, &o3)?;
                let mut row = json!({ "file": p.display().to_string(), "format": format!("{f:?}").to_lowercase() });
                // 写した品の STEP の長さを直せなかった実体など
                if !w.notes.is_empty() {
                    row["notes"] = json!(w.notes);
                }
                written.push(row);
            }
            let sc = scenes.iter().flatten().next().unwrap();
            let (lo, hi) = sc.bounds();
            let mut v = json!({
                    "written": written,
                    "configs": sc.configs,
                    "solids": sc.solids.iter().map(|x| x.name.clone()).collect::<Vec<_>>(),
                    "surfaces": sc.plates.iter().map(|x| x.name.clone()).collect::<Vec<_>>(),
                    "mechanics": sc.mechs.iter().map(|x| x.name.clone()).collect::<Vec<_>>(),
                    "rays_2d": scenes[0].as_ref().map(|x| x.rays.len()),
                    "rays_3d": scenes[1].as_ref().map(|x| x.rays.len()),
                    "bounds_mm": [lo, hi],
            });
            if l.whole_rays {
                v["hidden_rays_2d"] = json!(scenes[0].as_ref().map(|x| x.hidden_rays));
                v["hidden_rays_3d"] = json!(scenes[1].as_ref().map(|x| x.hidden_rays));
            }
            if !sensor_notes.is_empty() {
                v["notes"] = json!(sensor_notes);
            }
            (c.json, v)
        }
        Cmd::Report(a) => (a.c.json, report_cmd::report(*a)?),
        Cmd::Drawing(a) => (a.c.json, report_cmd::drawing(*a)?),
        Cmd::Optimize(a) => optimize_cmd::optimize(*a)?,
        Cmd::Tolerance {
            c,
            spec,
            set,
            trials,
            seed,
            out,
            comp_csv,
            results,
            no_resume,
            zmx,
        } => {
            let s = load(&c)?;
            let (v, configs) =
                zmx_merit::tolerance_settings(&c, spec.as_deref(), &set, (trials, seed), &zmx, s)?;
            let (vendors, reversed) = lensbench_engine::load::tolerance_vendors(&c.spec());
            let ms =
                lensbench_design::tolerance::spec_from_json_with(&v, configs, &vendors, &reversed)?;
            let oo = lensbench_design::tolerance::out_opts(&v)?;
            let header = match &results {
                Some(_) => lensbench_design::tolerance::runs_header(
                    &v,
                    &ms.problem.configs,
                    &vendors,
                    &reversed,
                )?,
                None => String::new(),
            };
            let ro = lensbench_runs::RunOpts {
                out: results.as_deref(),
                header,
                resume: !no_resume,
                ..Default::default()
            };
            let run = || progress::with(c.json, || lensbench_design::montecarlo::run_to(&ms, &ro));
            let r = match oo.threads {
                Some(t) => lensbench_core::with_threads(Some(t), run),
                None => run(),
            }
            .map_err(e)?;
            if let Some(path) = &out {
                let worst = r
                    .trials
                    .iter()
                    .filter_map(|t| t.eval.as_ref().map(|x| (x.merit, t)))
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                let Some((_, t)) = worst else {
                    return Err("--out: no trial could be traced".into());
                };
                let cs = lensbench_design::montecarlo::perturbed(&ms, &t.deltas).map_err(e)?;
                let mut p = ms.problem.clone();
                p.configs = cs;
                // 補償子は全追跡で合わせ直す（代理モデルの試行の値は 1 次の近似）
                let x = lensbench_design::montecarlo::evaluate(&ms, &t.deltas)
                    .map_or_else(|_| t.eval.as_ref().unwrap().comp.clone(), |e| e.comp);
                let sys = p.systems(&x).map_err(e)?;
                // .json は系ファイル（屈折率のずれ dn・disp も書ける）
                out_file::write_system(path, &sys[0], &[]).map_err(|x| match x {
                    AppError::Core(x)
                        if out_file::is_zmx(path)
                            && !matches!(x.base(), lensbench_core::Error::Io(_)) =>
                    {
                        format!("--out: {x} (write a .json system file)").into()
                    }
                    x => x,
                })?;
                text_out::warn_only_first(&sys);
            }
            let out = lensbench_design::tolerance::result_json(&ms, &r, &oo);
            for n in out["notes"].as_array().into_iter().flatten() {
                eprintln!(
                    "{}",
                    lensbench_core::i18n::warning(n.as_str().unwrap_or_default())
                );
            }
            if let Some(path) = &comp_csv {
                let csv = lensbench_design::tolerance::compensators_csv(&out)?;
                lensbench_core::vfs::write(path, csv).map_err(AppError::io_at(path))?;
            }
            (c.json, out)
        }
        Cmd::CatalogAdd {
            catalog,
            name,
            from,
            lens,
            block,
            glass_dir,
            lens_catalog,
            cfg,
            description,
            replace,
            json,
        } => {
            let cat = lensbench_project::UserCatalog::load_or_new(&catalog)?;
            if cat.items.contains_key(&name) && !replace {
                return Err(AppError::usage(format!(
                    "item {name} already exists (use --replace)"
                )));
            }
            if block.len() > 2 {
                return Err(AppError::usage(
                    "--block takes 1 or 2 values (the first and last of the range)",
                ));
            }
            let item = match (lens, block.is_empty()) {
                (Some(k), true) => {
                    let c = Common {
                        file: from.clone(),
                        glass_dir: glass_dir.clone(),
                        lens_catalog: lens_catalog.clone(),
                        cfg,
                        state: None,
                        path: None,
                        at: Vec::new(),
                        json,
                        save: None,
                        strict_macros: false,
                    };
                    lensbench_project::lens_item(&load(&c)?, k, &description)?
                }
                (None, false) => {
                    let txt = lensbench_core::vfs::read_to_string(&from)
                        .map_err(AppError::io_at(&from))?;
                    let p = lensbench_project::Project::from_json(&txt)?;
                    let look = lensbench_project::Registered::load(&lens_catalog)?;
                    let env = lensbench_project::Env {
                        step_files: None,
                        base: from.parent().map(|x| x.to_path_buf()).unwrap_or_default(),
                        glass_dirs: glass_dir.clone(),
                        catalog: Some(&look),
                    };
                    lensbench_project::blocks_item(&p, &env, &block, &description)?
                }
                _ => return Err(AppError::usage("give one of --lens and --block")),
            };
            // 読み直して足す（品を作る間にほかで足した品を消さない）
            let cat = lensbench_project::UserCatalog::update(&catalog, |cat| {
                if cat.items.contains_key(&name) && !replace {
                    return Err(format!("item {name} already exists (use --replace)").into());
                }
                cat.items.insert(name.clone(), item);
                Ok(())
            })?;
            (
                json,
                json!({ "catalog": catalog, "added": name, "items": cat.items.keys().collect::<Vec<_>>() }),
            )
        }
        Cmd::CatalogSearch {
            lens_catalog,
            glass_dir,
            kind,
            vendor,
            text,
            spec,
            fits,
            list_specs,
            json,
        } => {
            use lensbench_catalog::spec::{CatalogQuery, ItemKind, SpecFilter, SPEC_NAMES};
            if list_specs {
                let v: Vec<Value> = SPEC_NAMES
                    .iter()
                    .map(|(n, u, d)| json!({ "name": n, "unit": u, "doc": d }))
                    .collect();
                if !json {
                    for (n, u, d) in SPEC_NAMES {
                        println!("{n:<18} {u:<7} {d}");
                    }
                    return Ok((false, Value::Null));
                }
                return Ok((true, json!({ "specs": v })));
            }
            let q = CatalogQuery {
                kinds: kind
                    .iter()
                    .map(|k| {
                        ItemKind::parse(k)
                            .ok_or_else(|| AppError::usage(format!("--kind: unknown kind {k}")))
                    })
                    .collect::<Result<_, _>>()?,
                vendor,
                text,
                specs: spec
                    .iter()
                    .map(|s| SpecFilter::parse(s))
                    .collect::<Result<_, _>>()?,
                fits,
            };
            let v = lensbench_engine::browse::search(&lens_catalog, &glass_dir, &q)?;
            if !json {
                text_out::print_catalog_table(&v);
                return Ok((false, Value::Null));
            }
            (json, v)
        }
        Cmd::CatalogStep {
            files,
            hold,
            fold,
            json,
        } => {
            let v: Vec<Value> = files
                .iter()
                .map(|f| lensbench_engine::browse::step_size(f, hold, fold))
                .collect();
            let bad = v.iter().filter(|x| x.get("error").is_some()).count();
            if bad > 0 {
                partial_failure(format!("{bad} STEP files could not be read"));
            }
            if !json {
                for x in &v {
                    println!("{}", x["file"].as_str().unwrap_or(""));
                    match x["error"].as_str() {
                        Some(e) => text_out::say(&format!("  error: {e}")),
                        None => {
                            let (t, d) = (&x["thickness"], &x["diameter"]);
                            text_out::say(&match x["frame"].is_null() {
                                true => format!("  thickness {t} mm, diameter {d}"),
                                false => format!("  thickness {t} mm, diameter {d}, with frame"),
                            });
                            text_out::say(&format!("  {}", x["note"].as_str().unwrap_or("")));
                        }
                    }
                }
                return Ok((false, Value::Null));
            }
            (true, json!({ "files": v }))
        }
        Cmd::CadStep {
            catalog,
            item,
            cache,
            json,
        } => {
            #[cfg(target_arch = "wasm32")]
            {
                let _ = (catalog, item, cache, json);
                return Err("cad-step is not available in the web version".into());
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let cat = lensbench_project::UserCatalog::load(&catalog)?;
                let it = cat
                    .items
                    .get(&item)
                    .ok_or_else(|| format!("no item {item} in {}", catalog.display()))?;
                let dir = cache.unwrap_or_else(cad::default_cache_dir);
                let r = match cad::fetch_item(&dir, &item, it) {
                    Ok(r) => r,
                    Err(e) if it.url.is_empty() => return Err(e.into()),
                    Err(e) => {
                        return Err(e
                            .map_message(|e| format!("{e} (product page: {})", it.url))
                            .into())
                    }
                };
                if !json {
                    let p = r.path.display();
                    text_out::say(&match r.source {
                        cad::Source::Cache => format!("{p} (cache)"),
                        cad::Source::Store => format!("{p} (from the store)"),
                        cad::Source::Vendor => p.to_string(),
                        cad::Source::VendorUploaded => format!("{p} (also uploaded to the store)"),
                    });
                    for n in &r.store_notes {
                        text_out::say(&format!("  store: {n}"));
                    }
                    if let Some(m) = &r.measured {
                        text_out::say(&format!("  {}", m.note));
                    }
                    if r.notes.is_empty() {
                        text_out::say("  matches the simple outline");
                    }
                    for n in &r.notes {
                        text_out::say(&format!("  mismatch: {n}"));
                    }
                    return Ok((false, Value::Null));
                }
                (true, r.to_json())
            }
        }
        Cmd::CatalogList { catalog, json } => {
            let cat = lensbench_project::UserCatalog::load(&catalog)?;
            let v: Vec<Value> = cat
                .items
                .iter()
                .map(|(k, it)| json!({ "name": k, "description": it.description, "glass_catalogs": it.glass_catalogs, "blocks": it.blocks().len() }))
                .collect();
            (json, json!({ "items": v }))
        }
        Cmd::Coatings(a) => (a.json, coatings(&a)?),
        Cmd::CoatKinks {
            tables,
            key,
            min_score,
            json,
        } => (json, coat_kinks(&tables, &key, min_score)?),
        Cmd::CoatModel(a) => (a.json, coat_model(&a)?),
        Cmd::CoatCompact { model, out, json } => (json, coat_compact(&model, &out)?),
        Cmd::CoatFromLayers(a) => (a.json, coat_from_layers(&a)?),
        Cmd::CoatDesign {
            targets,
            name,
            materials,
            substrate,
            coating_file,
            glass_dir,
            layers,
            starts,
            d_max,
            slack,
            out,
            json,
        } => (
            json,
            coat_design(&CoatDesignArgs {
                targets: &targets,
                name: &name,
                materials: &materials,
                substrate: &substrate,
                coating_file: coating_file.as_deref(),
                glass_dir: &glass_dir,
                layers: &layers,
                starts,
                d_max,
                slack,
                out: out.as_deref(),
            })?,
        ),
    };
    if let Some(p) = &save {
        save_value(p, &out).map_err(AppError::io)?;
    }
    Ok((json_out, out))
}

struct CoatDesignArgs<'a> {
    targets: &'a [PathBuf],
    name: &'a str,
    materials: &'a [String],
    substrate: &'a str,
    coating_file: Option<&'a std::path::Path>,
    glass_dir: &'a [PathBuf],
    layers: &'a str,
    starts: usize,
    d_max: f64,
    slack: f64,
    out: Option<&'a std::path::Path>,
}

/// コマンドラインの入口（`lensbench` の実行ファイル）。clap の定義に解析の登録簿のサブコマンド（拡張の `Extensions::analysis` で足した解析も）を足し、
/// help（英語が元）を表示の言語に訳したもの
fn cli_command() -> clap::Command {
    cli_command_with(|_| true)
}

/// [`cli_command`] で、解析のサブコマンドの引数は `full` が真の名前だけ組む（ほかは名前と 1 行の説明だけ）。
/// 引数は設定のスキーマから作るので、起動のたびに全部組むと数 ms かかる（`--version`・`info` などにも）
fn cli_command_with(full: impl Fn(&str) -> bool) -> clap::Command {
    use clap::CommandFactory;
    let mut c = Cli::command().after_long_help(error::exit_code_help());
    for a in analyses().iter() {
        let m = a.meta();
        c = c.subcommand(if full(m.name) {
            analysis_cmd::command(a.as_ref())
        } else {
            clap::Command::new(m.name).about(m.about)
        });
    }
    let c = negative_numbers(c);
    // 英語の表示では訳さない（元が英語なので、木を回すだけ無駄になる）
    if lensbench_core::i18n::is_ja() {
        help_json::localize(c, &lensbench_core::i18n::translate_doc)
    } else {
        c
    }
}

/// `--dist -5`・`--pmag -0.5` のような負の数を値として受ける（入れ子のサブコマンドも）
fn negative_numbers(c: clap::Command) -> clap::Command {
    c.allow_negative_numbers(true)
        .mut_subcommands(negative_numbers)
}

/// 解析の登録簿（同梱の解析と、exe の入口で足した拡張の解析）
pub(crate) fn analyses() -> std::sync::Arc<lensbench_analysis::Analyses> {
    lensbench_engine::analyses()
}

/// 引数を解釈する（解析の登録簿のサブコマンドも）
fn parse_cli<I, T>(argv: I) -> Result<Cli, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    use clap::FromArgMatches;
    let argv: Vec<std::ffi::OsString> = argv.into_iter().map(Into::into).collect();
    // 引数のどこかに名前が出る解析だけ引数まで組む（`spot …`・`help spot`・`--threads 2 spot …`）。
    // 名前の出ない解析は呼ばれないので、名前と説明（`--help` の一覧・候補の提案に使う）だけでよい
    let named = |n: &str| argv.iter().any(|a| a.as_os_str() == n);
    let m = cli_command_with(named).try_get_matches_from(&argv)?;
    if let Some((name, sub)) = m.subcommand() {
        if let Some(a) = analyses().get(name).cloned() {
            let threads = m.try_get_one::<usize>("threads").ok().flatten().copied();
            let max_memory = m
                .try_get_one::<String>("max_memory")
                .ok()
                .flatten()
                .cloned();
            let cmd = analysis_cmd::parse(a.as_ref(), sub).map_err(|x| {
                // clap が「error: 」を付けるので、種類の前置きを付けない文（訳す）
                let m = lensbench_core::i18n::tr(&String::from(x));
                cli_command_with(named).error(clap::error::ErrorKind::ValueValidation, m)
            })?;
            let exact_pupil = m
                .try_get_one::<bool>("exact_pupil")
                .ok()
                .flatten()
                .copied()
                .unwrap_or(false);
            return Ok(Cli {
                threads,
                exact_pupil,
                max_memory,
                cmd: Cmd::Analysis(Box::new(cmd)),
            });
        }
    }
    let mut cli = Cli::from_arg_matches(&m)?;
    // optimize・zoom・focus-curve は明示した引数だけで設計の設定を上書きする（既定値のままの引数を区別する）
    if let Some((_, sub)) = m.subcommand() {
        match &mut cli.cmd {
            Cmd::Optimize(a) => a.given = search_cmd::Given::of(sub),
            Cmd::Zoom(a) => a.given = search_cmd::Given::of(sub),
            Cmd::FocusCurve(a) => a.given = search_cmd::Given::of(sub),
            _ => {}
        }
    }
    Ok(cli)
}

/// 拡張を入れてから CLI を動かす（外のクレートの exe の入口）
pub fn main_with(ext: lensbench_engine::Extensions) -> ExitCode {
    version::EXTENDED.store(true, std::sync::atomic::Ordering::Relaxed);
    lensbench_lang::register();
    if let Err(e) = ext.install() {
        eprintln!(
            "lensbench: {}",
            lensbench_core::i18n::translate(&e.to_string())
        );
        return ExitCode::FAILURE;
    }
    main()
}

pub fn main() -> ExitCode {
    // mimalloc 3.7 は使い終えた領域を OS に返すまでの時間の倍率の既定が 4 で、常駐中のメモリが多く残るので 1 にする
    // SAFETY: 整数の設定を書くだけで、ポインタを渡さない
    #[cfg(not(target_arch = "wasm32"))]
    unsafe {
        libmimalloc_sys::mi_option_set(libmimalloc_sys::mi_option_arena_purge_mult, 1)
    };
    error::quiet_broken_pipe();
    // 誤りの文・注意・help の訳の表（引数の誤りの訳にも使うので最初に）
    lensbench_lang::register();
    // 隠し: clap の定義を JSON で（マニュアルの CLI のページの元）
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if help_json::wants(&argv[1.min(argv.len())..]) {
        return exit(print_out(true, &help_json::help_json(cli_command())));
    }
    let cli = parse_cli(argv).unwrap_or_else(|e| clap_ja::fail(e));
    #[cfg(not(target_arch = "wasm32"))]
    coat_remote::install();
    // run はスレッド数・メモリの上限を自分では使わず、起動する Python に渡す
    if let Cmd::Run(a) = &cli.cmd {
        if let Some(m) = &cli.max_memory {
            std::env::set_var("LENSBENCH_MAX_MEMORY", m);
        }
        return run::finish(a, cli.threads);
    }
    glass_dirs::init_from_env();
    if let Some(m) = &cli.max_memory {
        lensbench_core::mem::set_default_budget(lensbench_core::mem::parse(m).ok().flatten());
    }
    let exact = cli.exact_pupil;
    exit(lensbench_core::with_threads(cli.threads, || {
        lensbench_core::par::with_exact_pupil(exact, || run(cli))
    }))
}

/// 結果を終了コードに（誤りは標準エラーに出す）
fn exit(r: Result<(), AppError>) -> ExitCode {
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error::report("lensbench", &e);
            ExitCode::from(e.exit_code())
        }
    }
}
