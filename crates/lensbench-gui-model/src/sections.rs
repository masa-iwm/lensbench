//! 系の設定の節

use lensbench_gui_base::i18n::tr;

/// 系の設定の節（目次の並び）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Sec {
    #[default]
    Aperture,
    Fields,
    Waves,
    Env,
    Catalogs,
    Detector,
    Other,
    /// 見るパラメータ（文書の値ではなく、作業の様子）
    Params,
}

impl Sec {
    pub const ALL: [Sec; 8] = [
        Sec::Aperture,
        Sec::Fields,
        Sec::Waves,
        Sec::Env,
        Sec::Catalogs,
        Sec::Detector,
        Sec::Other,
        Sec::Params,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Sec::Aperture => tr("Aperture and stop"),
            Sec::Fields => tr("Fields"),
            Sec::Waves => tr("Wavelengths"),
            Sec::Env => tr("Environment"),
            Sec::Catalogs => tr("Catalogs and coatings"),
            Sec::Detector => tr("Detector"),
            Sec::Other => tr("Other"),
            Sec::Params => tr("Parameters"),
        }
    }
}
