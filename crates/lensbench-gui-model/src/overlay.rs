//! レイアウト図に重ねる状態（.zmx のマルチコンフィグ・プロジェクトの状態・光束・BS の経路）の選び

use crate::plane::ViewPlane;
use lensbench_gui_base::i18n::{n_, tr};
use serde_json::{json, Map, Value};

/// 重ねる物の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// .zmx のマルチコンフィグ（名前は 1 始まりの番号）
    Cfg,
    State,
    Beam,
    /// BS の経路
    Path,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Cfg, Kind::State, Kind::Beam, Kind::Path];

    /// 欄の名前（訳の鍵）
    pub fn label(self) -> &'static str {
        match self {
            Kind::Cfg | Kind::State => n_("State"),
            Kind::Beam => n_("Beam"),
            Kind::Path => n_("BS path"),
        }
    }

    /// serve の layout の params・文書のファイルのキー
    fn key(self) -> &'static str {
        match self {
            Kind::Cfg => "cfgs",
            Kind::State => "states",
            Kind::Beam => "beams",
            Kind::Path => "beam_paths",
        }
    }

    /// serve の configs の答え v から、選べる物の名前
    fn names(self, v: &Value) -> Vec<String> {
        let key = match self {
            Kind::Cfg => {
                let n = v["cfgs"].as_u64().unwrap_or(1);
                return if n > 1 {
                    (1..=n).map(|k| k.to_string()).collect()
                } else {
                    Vec::new()
                };
            }
            Kind::State => "states",
            Kind::Beam => "beams",
            Kind::Path => "paths",
        };
        let names: Vec<String> = (v[key].as_array().into_iter().flatten())
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect();
        // 状態・経路は 2 つ以上で選べる（1 つなら今の系そのもの）。光束は 1 本でも今の系と違う
        if names.len() > usize::from(self != Kind::Beam) {
            names
        } else {
            Vec::new()
        }
    }
}

/// 選べる物 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub name: String,
    /// 1 つずつの選び（「すべて」を選んでいる間は [`Overlay::is_on`] が優先）
    pub on: bool,
}

/// レイアウト図に重ねる物の選び
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overlay {
    pub items: Vec<Item>,
    /// 「すべて」を選んでいる種類。名前の並びでなく印で持つので、後から足した物も重なる
    all: Vec<Kind>,
    /// k 番目を k 倍ずらす量 [dz, dy] mm
    pub offset: [f64; 2],
}

impl Overlay {
    /// 選べる物を serve の configs の答えに合わせる。同じ名前の選びと「すべて」は残す。serve に渡す選びが
    /// 変わったら true（レイアウトを頼み直す）
    pub fn update(&mut self, v: &Value) -> bool {
        let was = Kind::ALL.map(|k| self.pick(k));
        let mut items = Vec::new();
        for kind in Kind::ALL {
            for name in kind.names(v) {
                let on = (self.items.iter()).any(|x| x.on && x.kind == kind && x.name == name);
                items.push(Item { kind, name, on });
            }
        }
        self.items = items;
        Kind::ALL.map(|k| self.pick(k)) != was
    }

    /// 文書のファイルに書く選び（[`lensbench_docedit::board::Board::overlay`]。選んでいなければ空）
    pub fn filed(&self) -> Map<String, Value> {
        let mut m = Map::new();
        for kind in Kind::ALL {
            if self.is_all(kind) {
                m.insert(kind.key().into(), json!("all"));
                continue;
            }
            let on = self.of(kind).filter(|x| x.on).map(|x| x.name.as_str());
            let on: Vec<&str> = on.collect();
            if !on.is_empty() {
                m.insert(kind.key().into(), json!(on));
            }
        }
        if !m.is_empty() && self.offset != [0.0; 2] {
            m.insert("offset".into(), json!(self.offset));
        }
        m
    }

    /// ファイルの選びから。今は無い名前は、選べる物の一覧が届いたとき（[`Overlay::update`]）に外れる
    pub fn of_file(m: &Map<String, Value>) -> Overlay {
        let mut o = Overlay::default();
        for kind in Kind::ALL {
            match m.get(kind.key()) {
                Some(Value::String(s)) if s == "all" => o.set_all(kind, true),
                Some(Value::Array(a)) => {
                    let names = a.iter().filter_map(Value::as_str).map(str::to_owned);
                    let on = true;
                    o.items.extend(names.map(|name| Item { kind, name, on }));
                }
                _ => {}
            }
        }
        let by = m
            .get("offset")
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        o.offset = by.unwrap_or_default();
        o
    }

    /// 種類 kind の選べる物
    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(move |x| x.kind == kind)
    }

    pub fn is_all(&self, kind: Kind) -> bool {
        self.all.contains(&kind)
    }

    /// 「すべて」を選ぶ・外す（外すと、前に 1 つずつ選んでいた物に戻る）
    pub fn set_all(&mut self, kind: Kind, on: bool) {
        self.all.retain(|k| *k != kind);
        if on {
            self.all.push(kind);
        }
    }

    pub fn is_on(&self, x: &Item) -> bool {
        x.on || self.is_all(x.kind)
    }

    /// 1 つを選ぶ・外す。「すべて」から 1 つ外すと、残りを 1 つずつ選んだ形になる
    pub fn set(&mut self, kind: Kind, name: &str, on: bool) {
        let all = self.is_all(kind);
        self.set_all(kind, false);
        for x in self.items.iter_mut().filter(|x| x.kind == kind) {
            x.on = if x.name == name { on } else { x.on || all };
        }
    }

    /// serve の layout に渡す選び（カンマ区切りの名前か all。重ねなければ None）
    pub fn pick(&self, kind: Kind) -> Option<String> {
        // serve の all は、図を描く系が持つ物の全部（一覧が届く前でも、足した状態が入り、消した状態で誤らない）。
        // 光束だけは解析から外した物を除くので、名前で渡す
        if self.is_all(kind) && kind != Kind::Beam {
            return self.of(kind).next().map(|_| "all".into());
        }
        let v: Vec<&str> = (self.of(kind))
            .filter(|x| self.is_on(x))
            .map(|x| x.name.as_str())
            .collect();
        (!v.is_empty()).then(|| v.join(","))
    }

    /// 今の系も一緒に描くか: 1 つずつ選んだとき（選んだ物だけにすると、今見ている系が図から消える）。「すべて」は名前の
    /// 付いた物の全部。描くなら、状態でも経路でもない今の系の、図の一覧での名前
    pub fn with_current(&self) -> Option<String> {
        (self.any() && self.all.is_empty()).then(|| tr("Current system").into())
    }

    /// 重ねる物を選んであるか（[`Overlay::any`] と違い、「すべて」は選べる物が今無くても true）
    pub fn wanted(&self) -> bool {
        !self.all.is_empty() || self.any()
    }

    /// serve の layout・layout_export の params に足す物
    pub fn params(&self, plane: ViewPlane) -> Map<String, Value> {
        let mut m: Map<String, Value> = (Kind::ALL.into_iter())
            .filter_map(|k| Some((k.key().to_string(), json!(self.pick(k)?))))
            .collect();
        if let Some(name) = self.with_current() {
            m.insert("with_current".into(), json!(name));
        }
        let by = self.shift(plane);
        if !by.is_empty() {
            m.insert("offset".into(), json!(by));
        }
        m
    }

    /// 何か重ねているか
    pub fn any(&self) -> bool {
        self.items.iter().any(|x| self.is_on(x))
    }

    /// serve の layout の offset（[dx, dy, dz]。重ねていないかずらさなければ空）。縦は見る面の縦（xz 面なら x）
    pub fn shift(&self, plane: ViewPlane) -> Vec<f64> {
        let [dz, up] = self.offset;
        if !self.any() || self.offset == [0.0; 2] {
            Vec::new()
        } else if plane == ViewPlane::Xz {
            vec![up, 0.0, dz]
        } else {
            vec![0.0, up, dz]
        }
    }
}
