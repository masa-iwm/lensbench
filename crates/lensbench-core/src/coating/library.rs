//! 系の膜（[`Coatings`]）: 膜ファイル・実測表・モデルの置き場、フォルダの探索、境界の鍵

use super::*;

/// 境界の鍵（`膜|前の媒質|後の媒質`、鏡は後が `MIRROR`、屈折面での反射は `膜|入射側|反対側|R`）を分けたもの
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[doc(hidden)]
pub struct IfaceKey<'a> {
    pub(in crate::coating) coat: &'a str,
    pub after: After<'a>,
}

/// 境界の後ろ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[doc(hidden)]
pub enum After<'a> {
    /// 透過: 後ろの媒質の名前
    Medium(&'a str),
    /// 鏡
    Mirror,
    /// 屈折面での反射: 反対側の媒質の名前
    Reflect(&'a str),
}

impl<'a> IfaceKey<'a> {
    #[doc(hidden)]
    pub fn parse(key: &'a str) -> IfaceKey<'a> {
        let mut it = key.splitn(4, '|');
        let coat = it.next().unwrap_or("");
        let _before = it.next();
        let m2 = it.next().unwrap_or("");
        let after = if it.next() == Some("R") {
            After::Reflect(m2)
        } else if m2 == "MIRROR" {
            After::Mirror
        } else {
            After::Medium(m2)
        };
        IfaceKey { coat, after }
    }

    #[doc(hidden)]
    pub fn is_reflect(&self) -> bool {
        matches!(self.after, After::Reflect(_))
    }

    /// 後ろ（反射では反対側）が空気
    #[doc(hidden)]
    pub fn after_is_air(&self) -> bool {
        matches!(self.after, After::Medium("AIR") | After::Reflect("AIR"))
    }
}

/// 境界の膜の扱い
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoatKind {
    /// 膜なし（フレネル、鏡は金属基板）
    Bare,
    /// 理想膜 I.xx
    Ideal,
    /// 膜ファイルの薄膜（透過・鏡）
    Stack,
    /// 膜ファイルの表
    Table,
    /// 実測表
    Measured,
    /// 特性行列モデル（[`CoatModel`]）
    Model,
    /// 係数を計算で返す利用者の膜（[`crate::usercoating::CoatingModel`]）
    User,
    /// 膜ファイルになく、実測表もない（暗号化された膜など）
    Missing,
}

impl CoatKind {
    pub fn name(self) -> &'static str {
        match self {
            CoatKind::Bare => "bare",
            CoatKind::Ideal => "ideal",
            CoatKind::Stack => "stack",
            CoatKind::Table => "table",
            CoatKind::Measured => "measured",
            CoatKind::Model => "model",
            CoatKind::User => "user",
            CoatKind::Missing => "missing",
        }
    }

    /// 実測表が要る（なければ偏光追跡が止まる）
    pub fn needs_table(self) -> bool {
        matches!(self, CoatKind::Missing)
    }
}

/// 膜の透過の位相の約束
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PhaseConvention {
    /// OpticStudio と同じ: 層ごとの項 −Σ d_j Re(β²/q_j)（光線の層の中での横ずれの位相）を含む。
    /// β が層の屈折率に近づくと発散するので、膜のモデルは BMAX を超える β で止める
    #[default]
    OpticStudio,
    /// 層ごとの項を外す（波として解いた係数のまま。どの β でも有限で連続）。OpticStudio とは
    /// s・p 共通の位相だけ違う。層のわかる膜（膜ファイルの COAT）とモデルにだけ効き、実測表・TABLE・
    /// 理想膜・膜なしには効かない（層の項がない、または測った値そのもの）
    Physical,
}

/// TABLE 膜の垂直入射の扱い（表の 0° で s と p が違うとき）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableNormal {
    /// OpticStudio と同じ: 垂直入射（1 − cosθ < [`TABLE_NORMAL`]）だけ s に p の値を使い、
    /// その外は表の s を補間する（0° のすぐ外で s に段差が出る）
    #[default]
    OpticStudio,
    /// 段差なし: 0° の行の s を p で置き換えて補間する（連続。小さい角度で OpticStudio と違う）
    Continuous,
}

/// 系の膜: 膜ファイルと実測表
#[derive(Debug, Clone, Default)]
pub struct Coatings {
    pub file: CoatingFile,
    /// 境界の鍵 → 実測表
    pub measured: HashMap<String, Measured>,
    /// 膜の名前 → 特性行列モデル
    pub models: HashMap<String, CoatModel>,
    /// 膜の名前 → 係数を計算で返す利用者の膜（登録した一覧・膜のファイル形式から）
    pub user: HashMap<String, std::sync::Arc<dyn crate::usercoating::CoatingModel>>,
    /// 透過の位相の約束
    pub phase: PhaseConvention,
    /// TABLE 膜の垂直入射の扱い
    pub table_normal: TableNormal,
    /// 膜ファイルのフォルダから膜の名前で自動で読んだモデル・実測表（系の膜の名前 → ファイル）。
    /// [`Coatings::for_system`] が埋める
    pub auto: Vec<(String, PathBuf)>,
    /// 自動で読んだ実測表（`.lbct`）の境界の鍵（明示したモデルのある膜から外すため）
    pub auto_measured: Vec<String>,
    /// 登録した膜の一覧から入れた膜（系の膜の名前, 一覧の名前）。[`Coatings::for_system`] が埋める
    pub registered: Vec<(String, String)>,
    /// 自動で膜ファイルに入れた層の並び・表の膜の名前（近似の膜 `.lbcs`・登録した一覧・登録した形式。明示して読んだ
    /// モデル・実測表のある膜から外すため）
    pub auto_stacks: Vec<String>,
    /// 共有の置き場から取れなかった膜（系の膜の名前 → 理由）
    pub unfetched: HashMap<String, String>,
    /// 注意（同じ名前の膜が 2 か所にあり、先のものを使ったときなど）
    pub notes: Vec<String>,
    /// 偏光追跡の層の並びの境界の表（[`Coatings::stack_table`]）
    pub cos_tables: CosTables,
}

/// 系で使える膜の名前と由来（GUI の膜の欄の候補など）。[`Coatings::for_system`] の優先の順と同じ並び:
/// 系に書いた表、登録した膜の一覧、膜ファイル（COFN）、膜ファイルのフォルダの膜のファイル、フォルダの目録で共有の置き場から
/// 取る膜。同じ名前（大文字小文字は問わない）は先のものだけ
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CoatChoice {
    /// 膜の名前
    pub coat: String,
    /// 由来（`system`、登録した一覧の名前、膜ファイル・フォルダのファイルの名前、共有の置き場は `store`）
    pub origin: String,
}

/// 系 sys で使える膜の一覧（[`CoatChoice`]）。膜ファイル・フォルダが読めなければその分を飛ばす
pub fn coat_choices(sys: &System) -> Vec<CoatChoice> {
    let mut out: Vec<CoatChoice> = Vec::new();
    let mut push = |coat: &str, origin: &str| {
        if coat.is_empty() || out.iter().any(|c| c.coat.eq_ignore_ascii_case(coat)) {
            return;
        }
        out.push(CoatChoice {
            coat: coat.to_string(),
            origin: origin.to_string(),
        });
    };
    let mut keys: Vec<&String> = sys.coat_tables.keys().collect();
    keys.sort();
    for k in keys {
        push(k, "system");
    }
    let ext = crate::ext::current();
    for n in ext.coating_names() {
        if let Some(c) = ext.find_coating(&n) {
            push(&n, &c.name);
        }
    }
    let Some(path) = sys.coating_file.as_ref() else {
        return out;
    };
    let file_name = |p: &Path| {
        p.file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    if let Ok(f) = CoatingFile::load(path) {
        let mut names: Vec<&String> = f.coat.keys().chain(f.table.keys()).collect();
        names.sort();
        let origin = file_name(path);
        for n in names {
            push(n, &origin);
        }
    }
    let Some(dir) = path.parent().filter(|d| crate::vfs::is_dir(d)) else {
        return out;
    };
    let mut exts: Vec<String> = ["lbcb", "lbcm", "lbct", "lbcs"]
        .iter()
        .map(|e| e.to_string())
        .collect();
    for s in ext.coating_sources() {
        for e in s.extensions() {
            let e = e.to_ascii_lowercase();
            if !exts.contains(&e) {
                exts.push(e);
            }
        }
    }
    let mut files: Vec<PathBuf> = crate::vfs::read_dir(dir).unwrap_or_default();
    files.sort();
    for p in files {
        let (Some(stem), Some(e)) = (p.file_stem(), p.extension()) else {
            continue;
        };
        if exts.contains(&e.to_string_lossy().to_ascii_lowercase()) {
            push(&stem.to_string_lossy(), &file_name(&p));
        }
    }
    // フォルダに無く共有の置き場から取る膜（[`super::set_remote_lister`]）
    if let Some(list) = super::remote::remote_lister() {
        let mut names = list(dir);
        names.sort();
        for n in names {
            push(&n, "store");
        }
    }
    out
}

/// 系で使える表の膜（[`table_coats`]）の 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct TableCoat {
    /// 膜の名前
    pub coat: String,
    /// 由来（`system` は系に書いた表、ほかは膜ファイルの名前）
    pub origin: String,
    pub table: Table,
}

impl TableCoat {
    /// 位相（rs rp ts tp）が 0 でない行があるか
    pub fn has_phase(&self) -> bool {
        self.table
            .iter()
            .any(|(_, rows)| rows.iter().any(|r| r[5..].iter().any(|p| *p != 0.0)))
    }

    /// 行 [入射角 deg, 波長 µm, Rs, Rp, Ts, Tp]（位相は [`TableCoat::phases`]）
    pub fn rows(&self) -> Vec<[f64; 6]> {
        self.table
            .iter()
            .flat_map(|(a, rows)| rows.iter().map(|r| [*a, r[0], r[1], r[2], r[3], r[4]]))
            .collect()
    }

    /// 行ごとの位相 [rs, rp, ts, tp]（deg、[`TableCoat::rows`] と同じ並び）。位相が無ければ空
    pub fn phases(&self) -> Vec<[f64; 4]> {
        if !self.has_phase() {
            return Vec::new();
        }
        self.table
            .iter()
            .flat_map(|(_, rows)| rows.iter().map(|r| [r[5], r[6], r[7], r[8]]))
            .collect()
    }
}

/// 系 sys で使える表の膜: 系に書いた表（[`System::coat_tables`]、名前の順）と膜ファイル（COFN）の `TABLE`。
/// 同じ名前（大文字小文字は問わない）は先のものだけ（[`Coatings::for_system`] の優先と同じ）。膜ファイルが読めなければ
/// 系の表だけ
pub fn table_coats(sys: &System) -> Vec<TableCoat> {
    let mut out: Vec<TableCoat> = Vec::new();
    let mut push = |coat: &str, origin: &str, t: &Table| {
        if out.iter().any(|c| c.coat.eq_ignore_ascii_case(coat)) {
            return;
        }
        out.push(TableCoat {
            coat: coat.to_string(),
            origin: origin.to_string(),
            table: t.clone(),
        });
    };
    let mut keys: Vec<&String> = sys.coat_tables.keys().collect();
    keys.sort();
    for k in keys {
        push(k, "system", &sys.coat_tables[k]);
    }
    if let Some(path) = sys.coating_file.as_ref() {
        if let Ok(f) = CoatingFile::load(path) {
            let origin = path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut names: Vec<&String> = f.table.keys().collect();
            names.sort();
            for n in names {
                push(n, &origin, &f.table[n]);
            }
        }
    }
    out
}

/// 系 sys の膜を引くときに読みうる物: 膜ファイルとそのフォルダ、フォルダの中の膜のファイル（系が今使わない膜の物も）、
/// 実測表・モデル（`coating_tables`）。要求のファイルを限る場で、読んでよい物を決めるのに使う
#[doc(hidden)]
pub fn coating_places(sys: &System) -> Vec<PathBuf> {
    let mut out = sys.coating_tables.clone();
    if let Some(p) = &sys.coating_file {
        let dir = coating_dir(p);
        out.extend([p.clone(), dir.to_path_buf()]);
        out.extend(dir_files(dir).into_iter().flatten().map(|(_, (_, f))| f));
    }
    out
}

impl Coatings {
    /// 系の膜: 膜ファイル（zmx の COFN）、系に書いた表、登録した膜の一覧、膜ファイルの隣の自動の表、
    /// 系の実測表・モデルのファイル（[`System::coating_tables`]）。どれもなければ空（膜なし・理想膜）
    pub fn for_system(sys: &System) -> Result<Coatings> {
        let mut file = match &sys.coating_file {
            Some(p) => CoatingFile::load(p)?,
            None => CoatingFile::default(),
        };
        // 系に書いた表（フィルタ）は膜ファイルより優先
        for (k, t) in &sys.coat_tables {
            file.table.insert(k.clone(), t.clone());
        }
        let mut c = Coatings {
            file,
            measured: HashMap::new(),
            models: HashMap::new(),
            user: HashMap::new(),
            phase: PhaseConvention::default(),
            table_normal: TableNormal::default(),
            auto: Vec::new(),
            auto_measured: Vec::new(),
            registered: Vec::new(),
            auto_stacks: Vec::new(),
            unfetched: HashMap::new(),
            notes: Vec::new(),
            cos_tables: CosTables::default(),
        };
        c.apply_registered(sys);
        if let Some(dir) = sys.coating_file.as_deref().map(coating_dir) {
            c.load_dir_for(sys, dir)?;
        }
        for p in &sys.coating_tables {
            c.load_file(p)?;
        }
        Ok(c)
    }

    /// 系 sys が使う膜を、今の拡張の表（[`crate::ext::current`]）の登録した膜の一覧から入れる（優先の順は
    /// [`crate::usercoating`]）。入れたものは [`Coatings::registered`] に記録し、数を返す。膜ファイルに同じ名前の膜が
    /// あれば膜ファイルから外して一覧の方を使い、系に書いた表と同じ名前なら表の方を使う（どちらも注意を足す）
    pub fn apply_registered(&mut self, sys: &System) -> usize {
        let ext = crate::ext::current();
        if ext.coating_catalogs().is_empty() {
            return 0;
        }
        let mut n = 0;
        for coat in used_coats(sys) {
            if self.registered.iter().any(|(c, _)| *c == coat) {
                continue;
            }
            let Some(cat) = ext.find_coating(&coat) else {
                continue;
            };
            if sys.coat_tables.contains_key(&coat) {
                let note = format!(
                    "coating {coat}: the table in the system is used; the registered coating catalog {} also has {coat}",
                    cat.name
                );
                if !self.notes.contains(&note) {
                    self.notes.push(note);
                }
                continue;
            }
            if self.file.table.remove(&coat).is_some() | self.file.coat.remove(&coat).is_some() {
                let note = format!(
                    "coating {coat}: the registered coating catalog {} is used; {coat} in the coating file is not used",
                    cat.name
                );
                if !self.notes.contains(&note) {
                    self.notes.push(note);
                }
            }
            if self.merge_set(&coat, cat.set(), &cat.name, true) {
                self.registered.push((coat, cat.name.clone()));
                n += 1;
            }
        }
        n
    }

    /// 膜の組 set の膜 coat（大文字小文字は問わない）を、系の名前 coat で入れる（あれば true）。auto なら自動で入れたものとして
    /// 記録する（明示して読んだモデル・実測表が勝つ）。層の材料が膜ファイルの同じ名前の材料と違えば `<材料>@<origin>` に替える
    pub(in crate::coating) fn merge_set(
        &mut self,
        coat: &str,
        set: &crate::usercoating::CoatingSet,
        origin: &str,
        auto: bool,
    ) -> bool {
        if !auto {
            // 明示して読んだもので置き換える膜は、一覧・フォルダから入れた記録から外す
            self.registered.retain(|(c, _)| c != coat);
            self.auto.retain(|(c, _)| c != coat);
        }
        let mut hit = false;
        let stack = set
            .coat
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(coat))
            .map(|(_, l)| l.clone());
        if let Some(mut ls) = stack {
            for l in &mut ls {
                let Some(rows) = set.mate.get(&l.mat) else {
                    continue; // 系のガラスの表で引く
                };
                match self.file.mate.get(&l.mat) {
                    None => {
                        self.file.mate.insert(l.mat.clone(), rows.clone());
                    }
                    Some(r) if r == rows => {}
                    Some(_) => {
                        let m = format!("{}@{origin}", l.mat);
                        self.file.mate.insert(m.clone(), rows.clone());
                        l.mat = m;
                    }
                }
            }
            self.file.coat.insert(coat.to_string(), ls);
            if auto {
                self.auto_stacks.push(coat.to_string());
            }
            hit = true;
        }
        if let Some((_, t)) = set.table.iter().find(|(k, _)| k.eq_ignore_ascii_case(coat)) {
            self.file.table.insert(coat.to_string(), t.clone());
            if auto && !self.auto_stacks.iter().any(|c| c == coat) {
                self.auto_stacks.push(coat.to_string());
            }
            hit = true;
        }
        if let Some((_, m)) = set
            .models
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(coat))
        {
            self.models.insert(coat.to_string(), m.clone());
            hit = true;
        }
        if let Some((_, m)) = set.user.iter().find(|(k, _)| k.eq_ignore_ascii_case(coat)) {
            self.user.insert(coat.to_string(), m.clone());
            // 自動で入れた利用者の膜は、明示して読んだモデル・実測表に負ける（層の並びと同じ扱い）
            if auto && !self.auto_stacks.iter().any(|c| c == coat) {
                self.auto_stacks.push(coat.to_string());
            }
            hit = true;
        }
        for (key, m) in &set.measured {
            let mut it = key.splitn(2, '|');
            let (c0, rest) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
            if c0.eq_ignore_ascii_case(coat) {
                let k = format!("{coat}|{rest}");
                self.measured.insert(k.clone(), m.clone());
                if auto {
                    self.auto_measured.push(k);
                } else {
                    self.auto_measured.retain(|a| *a != k);
                }
                hit = true;
            }
        }
        hit
    }

    /// フォルダ dir から、系 sys が使う膜のうち膜ファイルで決まらないもの（暗号化された膜など）の
    /// モデル・実測表を膜の名前で探して読む。ファイル名は `<膜の名前>.lbcb`・`.lbcm`・`.lbct`、
    /// 層のわかる近似の膜なら `.lbcs`（膜ファイルの形式で COAT とその材料の MATE）
    /// （大文字小文字は区別しない。同じ膜で複数あれば lbcb・lbcm・lbct・lbcs の順に 1 つ）。
    /// 使う膜だけ読む。読んだものは [`Coatings::auto`] に記録し、読んだ数を返す。
    /// 後から [`Coatings::load_file`] で読んだもの（明示の指定）が勝つ
    pub fn load_dir_for(&mut self, sys: &System, dir: &Path) -> Result<usize> {
        let (keys, _) = media_keys(sys);
        let mut want: Vec<&str> = Vec::new();
        for k in keys.iter().flatten() {
            let coat = IfaceKey::parse(k).coat;
            if coat.is_empty()
                || coat == "-"
                || coat.starts_with("I.")
                || self.file.table.contains_key(coat)
                || self.file.coat.contains_key(coat)
                || self.registered.iter().any(|(c, _)| c == coat)
                || want.contains(&coat)
            {
                continue;
            }
            want.push(coat);
        }
        if (want.is_empty() && self.registered.is_empty()) || !crate::vfs::is_dir(dir) {
            return Ok(0);
        }
        let ext = crate::ext::current();
        let found = dir_files(dir)?;
        // 登録した一覧の膜と同じ名前のファイルは使わない（一覧が先）
        for (coat, cat) in &self.registered {
            if let Some((_, p)) = found.get(&coat.to_uppercase()) {
                let note = format!(
                    "coating {coat}: the registered coating catalog {cat} is used; the file {} in the coating folder is not used",
                    p.display()
                );
                if !self.notes.contains(&note) {
                    self.notes.push(note);
                }
            }
        }
        let mut n = 0;
        for coat in want {
            // フォルダに無ければ、共有の置き場から取る（[`set_remote_loader`]、配る版で膜のモデルを外したとき）
            let remote;
            let p = match found.get(&coat.to_uppercase()) {
                Some((_, p)) => p,
                None => match super::remote::remote_loader().map(|f| f(dir, coat)) {
                    Some(Ok(Some(r))) => {
                        remote = r;
                        &remote
                    }
                    Some(Err(why)) => {
                        self.unfetched.insert(coat.to_string(), why);
                        continue;
                    }
                    Some(Ok(None)) | None => continue,
                },
            };
            // 足した形式（同梱と同じ拡張子なら足した方）
            let reader = p
                .extension()
                .and_then(|e| ext.coating_source_for(&e.to_string_lossy()).cloned());
            if let Some(r) = reader {
                let set = r.load(p)?;
                let origin = p
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if !self.merge_set(coat, &set, &origin, true) {
                    let path = p.display();
                    invalid!("{path}: no coating {coat} (the file name and the coating name inside differ)");
                }
                self.auto.push((coat.to_string(), p.clone()));
                n += 1;
                continue;
            }
            let lbcs = p
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lbcs"));
            if lbcs {
                // 層のわかる近似の膜（膜ファイルの形式）: 膜を系の名前で入れ、足りない材料も足す
                let f = CoatingFile::load(p)?;
                let Some(ls) = f
                    .coat
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(coat))
                    .map(|(_, l)| l.clone())
                else {
                    let path = p.display();
                    invalid!("{path}: no COAT for coating {coat} (the file name and the coating name inside differ)");
                };
                for (m, rows) in f.mate {
                    self.file.mate.entry(m).or_insert(rows);
                }
                self.file.coat.insert(coat.to_string(), ls);
                self.auto_stacks.push(coat.to_string());
                self.auto.push((coat.to_string(), p.clone()));
                n += 1;
                continue;
            }
            let mut one = Coatings::default();
            one.load_file(p)?;
            // ファイルの中の膜の名前の大文字小文字が系と違っても、系の名前で引けるようにする
            let mut hit = false;
            for (name, m) in one.models {
                if name.eq_ignore_ascii_case(coat) {
                    self.models.insert(coat.to_string(), m);
                    hit = true;
                }
            }
            for (key, m) in one.measured {
                let mut it = key.splitn(2, '|');
                let (c0, rest) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
                if c0.eq_ignore_ascii_case(coat) {
                    let k = format!("{coat}|{rest}");
                    self.measured.insert(k.clone(), m);
                    self.auto_measured.push(k);
                    hit = true;
                }
            }
            if !hit {
                let path = p.display();
                invalid!("{path}: no model or measured table for coating {coat} (the file name and the coating name inside differ)");
            }
            self.auto.push((coat.to_string(), p.clone()));
            n += 1;
        }
        Ok(n)
    }

    pub fn add_measured(&mut self, key: &str, m: Measured) -> Result<()> {
        if m.data.len() != m.wavelengths.len()
            || m.data.iter().any(|r| r.len() != m.angles_deg.len())
        {
            invalid!("size of measured table {key}");
        }
        if m.angles_deg.windows(2).any(|w| !(w[0] < w[1])) {
            invalid!("the angles of measured table {key} are not ascending");
        }
        self.measured.insert(key.to_string(), m);
        Ok(())
    }

    /// 境界 key の膜の扱い（[`Coatings::prepare`] もこの判定で係数の作り方を選ぶ）
    pub fn kind(&self, key: &str) -> CoatKind {
        self.resolve(&IfaceKey::parse(key), key)
    }

    /// 分けた境界の鍵 k（元の文字列 key）の膜の扱い。優先の順: 膜ファイルの表、膜なし、理想膜、膜ファイルの薄膜、
    /// 実測表（透過・鏡だけ）、モデル（その向きのデータがあるとき）
    pub(in crate::coating) fn resolve(&self, k: &IfaceKey, key: &str) -> CoatKind {
        let coat = k.coat;
        if self.file.table.contains_key(coat) {
            CoatKind::Table
        } else if coat == "-" {
            CoatKind::Bare
        } else if coat.starts_with("I.") {
            CoatKind::Ideal
        } else if self.file.coat.contains_key(coat) {
            CoatKind::Stack
        } else if self.user.contains_key(coat) {
            CoatKind::User
        } else if !k.is_reflect() && self.measured.contains_key(key) {
            CoatKind::Measured
        } else if self.models.get(coat).is_some_and(|m| {
            if k.after == After::Mirror {
                m.mirror.is_some()
            } else {
                m.has_transmit()
            }
        }) {
            CoatKind::Model
        } else {
            CoatKind::Missing
        }
    }

    /// 膜のモデルのファイル（[`parse_models`] の形式）を読み、モデルの数を返す
    pub fn load_models(&mut self, path: &Path) -> Result<usize> {
        let b =
            crate::vfs::read(path).map_err(|e| Error::Io(format!("{}: {e}", path.display())))?;
        let v = if is_models_bin(&b) {
            parse_models_bin(&b)
        } else {
            std::str::from_utf8(&b)
                .map_err(|_| Error::Invalid("not UTF-8".into()))
                .and_then(parse_models)
        }
        .map_err(|e| match e {
            Error::Invalid(m) => Error::Invalid(format!("{}: {m}", path.display())),
            e => e,
        })?;
        let n = v.len();
        // 自動で読んだ実測表は、明示したモデルのある膜から外す（実測表はモデルより先に引かれる）
        let names: Vec<String> = v.iter().map(|(c, _)| c.clone()).collect();
        self.models.extend(v);
        self.registered.retain(|(c, _)| !names.contains(c));
        let auto = std::mem::take(&mut self.auto_measured);
        for k in auto {
            let coat = IfaceKey::parse(&k).coat;
            if names.iter().any(|c| c == coat) {
                self.measured.remove(&k);
            } else {
                self.auto_measured.push(k);
            }
        }
        self.drop_auto_stacks();
        Ok(n)
    }

    /// 自動で入れた層の並び・表（[`Coatings::auto_stacks`]）のうち、後から明示して読んだモデル・実測表のある膜を
    /// 膜ファイルから外す（膜ファイルの COAT・TABLE はモデル・実測表より先に引かれるので、外さないと明示の指定が負ける）
    fn drop_auto_stacks(&mut self) {
        let mut keep = Vec::new();
        for coat in std::mem::take(&mut self.auto_stacks) {
            let pre = format!("{coat}|");
            // 一覧から入れたモデルは明示ではない（明示して読めば registered から外れる）
            let from_catalog = self.registered.iter().any(|(c, _)| *c == coat);
            let explicit = (self.models.contains_key(&coat) && !from_catalog)
                || self
                    .measured
                    .keys()
                    .any(|k| k.starts_with(&pre) && !self.auto_measured.contains(k));
            if explicit {
                self.file.coat.remove(&coat);
                self.file.table.remove(&coat);
                self.user.remove(&coat);
            } else {
                keep.push(coat);
            }
        }
        self.auto_stacks = keep;
    }

    /// 実測表（LBCT）か膜のモデル（LBCM）のファイルを、1 行目で見分けて読む。拡張子を足した膜のファイル形式
    /// （[`crate::ext::Ext::add_coating_source`]）が読むなら、それで読んだ膜をすべて入れる（読んだ膜の数を返す）
    pub fn load_file(&mut self, path: &Path) -> Result<usize> {
        let reader = path.extension().and_then(|e| {
            crate::ext::current()
                .coating_source_for(&e.to_string_lossy())
                .cloned()
        });
        if let Some(r) = reader {
            let set = r.load(path)?;
            let origin = path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default();
            let names = set.names();
            for c in &names {
                self.merge_set(c, &set, &origin, false);
            }
            self.drop_auto_stacks();
            return Ok(names.len());
        }
        let b =
            crate::vfs::read(path).map_err(|e| Error::Io(format!("{}: {e}", path.display())))?;
        if is_models_bin(&b) {
            return self.load_models(path);
        }
        let txt = String::from_utf8_lossy(&b);
        let first = txt
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .unwrap_or("");
        if first == MODEL_HEADER {
            self.load_models(path)
        } else {
            self.load_measured(path)
        }
    }

    /// 実測表のファイル（[`parse_measured`] の形式）を読み、表の数を返す
    pub fn load_measured(&mut self, path: &Path) -> Result<usize> {
        let txt = crate::vfs::read_to_string(path)
            .map_err(|e| Error::Io(format!("{}: {e}", path.display())))?;
        let v = parse_measured(&txt).map_err(|e| match e {
            Error::Invalid(m) => Error::Invalid(format!("{}: {m}", path.display())),
            e => e,
        })?;
        let n = v.len();
        for (k, m) in v {
            self.auto_measured.retain(|a| *a != k);
            let coat = IfaceKey::parse(&k).coat;
            self.registered.retain(|(c, _)| c != coat);
            self.add_measured(&k, m)?;
        }
        self.drop_auto_stacks();
        Ok(n)
    }

    /// 材料の複素屈折率（MATE の表、なければ系のガラス）
    pub(in crate::coating) fn mat_n(&self, sys: &System, name: &str, wl: f64) -> Result<C64> {
        if let Some(m) = self.file.mate.get(name) {
            if m.is_empty() {
                invalid!("coating material {name} has no data");
            }
            let xs: Vec<f64> = m.iter().map(|r| r[0]).collect();
            // 表の中は隣の 2 行の線形、外は近い方の端の行の値（外挿しない）。OpticStudio 2026 R1.01 と同じ
            // （2026-11-13 実測: 7 膜 0.30〜1.10 µm で反射率・透過率 5e-8、位相 5e-5° 一致。OpticStudio は注意も出さない。
            // 膜厚を波の単位から直す基準波長の n も同じ）。1 行だけの材料は分散なし
            let n: Vec<f64> = m.iter().map(|r| r[1]).collect();
            let k: Vec<f64> = m.iter().map(|r| r[2]).collect();
            // N = n + ik の約束で吸収は k < 0（文献の n − ik の k は符号を変えて書く）。k > 0 は増幅する媒質になる。
            // 使う波長で補間した k を見る。OpticStudio 標準の COATING.DAT にも数値の誤差で +1e-11〜+5e-7 の行が
            // あるので（赤外の端の行など）、それより大きい正の k だけを誤りにする（値はそのまま使う）
            let kk = interp(wl, &xs, &k);
            if kk > MATE_K_POS_TOL {
                invalid!("coating material {name} has a positive k ({kk} at {wl} µm); write absorption as k < 0");
            }
            return Ok(C64::new(interp(wl, &xs, &n), interp(wl, &xs, &k)));
        }
        match sys.glasses.get(name) {
            Some(g) => Ok(C64::new(
                g.index(wl, sys.temperature, sys.pressure, sys.adjust_index),
                0.0,
            )),
            None => invalid!(
                "coating material {name} is neither in the coating file nor in the glass catalogs"
            ),
        }
    }
}

/// 系 sys の面が使う膜の名前（膜なし・理想膜を除く。最初に出た順）
fn used_coats(sys: &System) -> Vec<String> {
    let (keys, _) = media_keys(sys);
    let mut v: Vec<String> = Vec::new();
    for k in keys.iter().flatten() {
        let coat = IfaceKey::parse(k).coat;
        if coat.is_empty() || coat == "-" || coat.starts_with("I.") || v.iter().any(|c| c == coat) {
            continue;
        }
        v.push(coat.to_string());
    }
    v
}

/// 面ごとの境界の鍵（`膜|前の媒質|後の媒質（鏡は MIRROR）`、境界でなければ None）と、各面の前の媒質の名前
pub fn media_keys(sys: &System) -> (Vec<Option<String>>, Vec<String>) {
    let sf = &sys.surfaces;
    let mut keys = vec![None; sf.len()];
    let mut before = vec!["AIR".to_string(); sf.len()];
    let mut prev = "AIR".to_string();
    let mut nprev = sys.n(0)[0];
    for (k, d) in sf.iter().enumerate() {
        before[k] = prev.clone();
        if d.ignore || d.is_coord_break() {
            continue;
        }
        // 像面は前の媒質のまま（[`crate::media::resolve`]）
        let after = if d.is_mirror() || sys.image_keeps_medium(k) {
            prev.clone()
        } else {
            d.mat.label()
        };
        // 名前の違う媒質は、ある波長で屈折率が同じでも境界にする（他の波長でフレネルが抜けないように）。
        // 複屈折材の板の入口・出口も境界にする（同じ材料の常光どうしでも、異常光の成分に Fresnel がある）
        if k > 0
            && (!d.coat.is_empty()
                || d.is_mirror()
                || after != prev
                || (sys.n(k)[0] - nprev).abs() > 1e-12
                || d.bire.is_some())
        {
            let c = if d.coat.is_empty() { "-" } else { &d.coat };
            keys[k] = Some(match &d.reflect {
                // 屈折面での反射（ゴースト）: `膜|入射側|反対側|R`
                Some(r) if d.is_mirror() => format!("{c}|{prev}|{}|R", r.mat),
                _ => {
                    let a = if d.is_mirror() { "MIRROR" } else { &after };
                    format!("{c}|{prev}|{a}")
                }
            });
        }
        if !d.is_mirror() {
            prev = after;
        }
        nprev = sys.n(k)[0];
    }
    (keys, before)
}

/// 媒質の内部透過率（厚さ 1 mm あたりの強度。IT データがない・波長が範囲外なら None）。偏光追跡と非順次の追跡の吸収
pub fn internal_t(g: &glass::Glass, wl: f64) -> Option<f64> {
    if g.it.is_empty() {
        return None;
    }
    // 多くは波長の順に並んでいるので、並んでいなければだけ並べ替えた写しを作る
    let sorted;
    let it: &[[f64; 3]] = if g.it.is_sorted_by(|a, b| a[0] <= b[0]) {
        &g.it
    } else {
        let mut v = g.it.clone();
        v.sort_by(|a, b| a[0].total_cmp(&b[0]));
        sorted = v;
        &sorted
    };
    let n = it.len();
    if !(it[0][0] <= wl && wl <= it[n - 1][0]) {
        return None;
    }
    // interp と同じ線形補間（両端は端の値）を、内部透過率と厚さの 2 列で同じ区間について
    let col = |k: usize| {
        if n == 1 || wl <= it[0][0] {
            return it[0][k];
        }
        if wl >= it[n - 1][0] {
            return it[n - 1][k];
        }
        let i = it.partition_point(|r| r[0] <= wl) - 1;
        let t = (wl - it[i][0]) / (it[i + 1][0] - it[i][0]);
        it[i][k] + t * (it[i + 1][k] - it[i][k])
    };
    Some(col(1).powf(1.0 / col(2)))
}

/// 膜ファイル p のフォルダ（作業フォルダの中のファイル名だけなら "."）
fn coating_dir(p: &Path) -> &Path {
    match p.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    }
}

/// 膜のフォルダ dir の膜のファイル: 膜の名前（大文字）→ (拡張子の順位, パス)。拡張子の順位は同梱の 4 つ、続けて
/// 足した形式だけの拡張子（新しい形式が先）で、同じ名前なら順位の前のもの
fn dir_files(dir: &Path) -> Result<HashMap<String, (usize, PathBuf)>> {
    let ext = crate::ext::current();
    let mut exts: Vec<String> = ["lbcb", "lbcm", "lbct", "lbcs"]
        .iter()
        .map(|e| e.to_string())
        .collect();
    for s in ext.coating_sources() {
        for e in s.extensions() {
            let e = e.to_ascii_lowercase();
            if !exts.contains(&e) {
                exts.push(e);
            }
        }
    }
    let files =
        crate::vfs::read_dir(dir).map_err(|e| Error::Io(format!("{}: {e}", dir.display())))?;
    let mut found: HashMap<String, (usize, PathBuf)> = HashMap::new();
    for p in files {
        let (Some(stem), Some(ext)) = (p.file_stem(), p.extension()) else {
            continue;
        };
        let ext = ext.to_string_lossy().to_ascii_lowercase();
        let Some(rank) = exts.iter().position(|e| *e == ext) else {
            continue;
        };
        let name = stem.to_string_lossy().to_uppercase();
        if found.get(&name).is_none_or(|(r, _)| rank < *r) {
            found.insert(name, (rank, p));
        }
    }
    Ok(found)
}

/// 系 sys の膜の値を決めるファイル（[`Coatings::for_system`] が読む順）: 膜ファイル、膜ファイルのフォルダの、系の膜と
/// 同じ名前のファイル、実測表・モデル（`coating_tables`）。フォルダのファイルは、膜ファイル・系の表・登録した一覧で
/// 決まる膜でも名前が同じなら入れる（多めに数える。系の hash に入れて、膜のファイルを替えたことを見分けるため）。
/// 見つからないファイル（膜ファイル・表）もそのまま入れる
pub fn coating_files(sys: &System) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(p) = &sys.coating_file {
        out.push(p.clone());
        if let Ok(found) = dir_files(coating_dir(p)) {
            let (keys, _) = media_keys(sys);
            let mut coats: Vec<String> = keys
                .iter()
                .flatten()
                .map(|k| IfaceKey::parse(k).coat.to_uppercase())
                .filter(|c| !c.is_empty() && c != "-" && !c.starts_with("I."))
                .collect();
            coats.sort();
            coats.dedup();
            out.extend(
                coats
                    .iter()
                    .filter_map(|c| found.get(c))
                    .map(|x| x.1.clone()),
            );
        }
    }
    out.extend(sys.coating_tables.iter().cloned());
    out
}
