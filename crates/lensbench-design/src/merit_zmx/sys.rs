//! 評価関数の行を写すのに使う系の様子

/// 行を写すのに使う系の様子（[`ZmxSys::of`]）。既定は回転対称で、EFLA の単レンズを確かめない
#[derive(Debug, Clone, PartialEq)]
pub struct ZmxSys {
    /// 面の後の媒質が空気でないか（EFLA は面 Surf の前が空気・後がガラスで Surf + 1 の後が空気の単レンズだけ読む。空なら確かめない）
    pub glass: Vec<bool>,
    /// 回転対称か（でなければ X の向きの EFLX・CARD は読まない。lensbench の近軸追跡は Y-Z 面）
    pub symmetric: bool,
    /// 主波長がマルチコンフィグで変わるか（変われば EFFL・PIMH などの波長は主波長と同じ番号でも番号のまま読む。
    /// OpticStudio は Wave 0 を置いたときの主波長の番号にして保存する）
    pub primary_varies: bool,
    /// 視野が角度か（グリッド歪曲の係数 ABCD・DISA は角の tan での微分で長さ。高さの視野では長さの比で単位がない）
    pub angle_field: bool,
    /// 系の射影方式が f tan θ か。違えば、読んだ歪曲の項に f tan θ と書く（OpticStudio の歪曲の演算子は f tan θ だけ）
    pub tan: bool,
    /// 構成の数（ZTHI は構成をまたぐ項で、すべての構成を使う）
    pub configs: usize,
    /// 視野ごとに軸外か（1 始まりの視野 i は `off_axis[i - 1]`。軸外の DENC・DENF に知らせを出す。空なら視野 1 だけ軸上とみなす）
    pub off_axis: Vec<bool>,
    /// 最短と最長の波長の番号（1 始まり。AXCL・LACL・SPCH の波長 0 はこの 2 つの差）。どの波長かが構成で変わるときと、分からないときは None
    pub wave_ends: Option<(usize, usize)>,
    /// 構成ごとの様子（構成 1 から）。CONF の後の行はその構成の系で読む。空ならどの構成も上の値
    pub each: Vec<ZmxSys>,
}

impl Default for ZmxSys {
    fn default() -> Self {
        ZmxSys {
            glass: Vec::new(),
            symmetric: true,
            primary_varies: false,
            tan: true,
            angle_field: true,
            configs: 1,
            off_axis: Vec::new(),
            wave_ends: None,
            each: Vec::new(),
        }
    }
}

impl ZmxSys {
    pub fn of(s: &lensbench_core::System) -> ZmxSys {
        Self::one(s, super::waves::ends(s))
    }

    /// 今の構成の様子。`wave_ends` は全部の構成を見て決める値なので、構成ごとに求め直さずに渡す
    fn one(s: &lensbench_core::System, wave_ends: Option<(usize, usize)>) -> ZmxSys {
        ZmxSys {
            glass: s
                .surfaces
                .iter()
                .map(|f| f.mat.is_medium() && !f.mat.is_air())
                .collect(),
            symmetric: s.symmetric(),
            primary_varies: s.configs().is_some_and(|c| {
                c.rows
                    .iter()
                    .any(|r| r.param.kind == lensbench_core::param::Kind::Primary)
            }),
            tan: s.projection.is_tan(),
            angle_field: lensbench_core::seidel::distortion_in_tan(s),
            configs: s.configs().map_or(1, |c| c.n),
            off_axis: s.fields.iter().map(|f| f.x != 0.0 || f.y != 0.0).collect(),
            wave_ends,
            each: Vec::new(),
        }
    }

    /// マルチコンフィグの系の様子。面の傾き・媒質・視野は構成で変わるので、構成ごとにも見る（組めない構成は今の構成の値）
    pub fn with_configs(s: &lensbench_core::System) -> ZmxSys {
        let mut sys = Self::of(s);
        let n = s.configs().map_or(0, |c| c.n);
        sys.each = (1..=n)
            .map(|k| {
                s.config(k)
                    .map_or_else(|_| sys.clone(), |s| Self::one(&s, sys.wave_ends))
            })
            .collect();
        sys
    }

    /// 構成 config（1 始まり）の様子
    pub(super) fn at(&self, config: i64) -> &ZmxSys {
        usize::try_from(config)
            .ok()
            .and_then(|c| self.each.get(c.checked_sub(1)?))
            .unwrap_or(self)
    }
}
