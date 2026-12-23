//! Web Worker との受け渡しの形。画面の側と計算の側（別の wasm のインスタンス）で、
//! 要求（呼び出しの並び）・結果・ファイルの変更（[`lensbench_core::vfs`]）をバイト列にする。
//!
//! 形はリトルエンディアンの長さ付き（u32 の長さ＋中身）。JSON は文字列のまま、配列は f64 の並び。
//! 3D のレイアウト図は網が大きいので、JSON にせず [`Layout3d::to_bytes`] の形で渡す。

use serde_json::Value;

use crate::worker::{Arrays, Call, CallErr};
use lensbench_engine::{Answer, Layout3d};

/// ファイルの変更（パス、中身。None は消した）
pub(crate) type Files = Vec<(String, Option<Vec<u8>>)>;

/// 計算の側へ渡す要求
#[derive(Debug, PartialEq)]
pub(crate) struct Request {
    /// 要求の番号（1 から。中断・停止をこの要求に限る、[`crate::worker::entry`]）
    pub id: u32,
    pub threads: Option<usize>,
    /// どの文書の場で回すか（GUI の文書の番号。計算の Web Worker は文書ごとに場を持つ）
    pub doc: u64,
    /// 閉じた文書（回す前にその場を捨てる）
    pub close: Vec<u64>,
    /// 呼び出し（型の要求は serde の JSON で渡す）
    pub calls: Vec<Call>,
    pub files: Files,
}

/// 結果の中身。[`Body::Json`] と [`Body::Text`] は JSON の文で渡し、読むとどちらも [`Body::Json`] になる
#[derive(Debug, PartialEq)]
pub(crate) enum Body {
    Json(Value),
    /// もう JSON の文になっているもの（[`Answer::Text`]）
    Text(String),
    /// 3D のレイアウト図（型のまま）
    Layout3d(Box<Layout3d>),
}

/// 渡すときの [`Body`] の印（0 は誤り）
const JSON: u8 = 1;
const LAYOUT_3D: u8 = 2;

impl Body {
    pub(crate) fn of(a: Answer) -> lensbench_core::Result<Body> {
        Ok(match a {
            Answer::Text(t) => Body::Text(t),
            Answer::Layout3d(t) => Body::Layout3d(t),
            a => Body::Json(a.into_json()?),
        })
    }

    /// JSON の結果と型の答え（型の答えなら JSON の値は null。[`crate::worker::Reply`] の形）
    pub(crate) fn split(self) -> (Value, Option<Answer>) {
        match self {
            Body::Json(v) => (v, None),
            Body::Text(t) => (serde_json::from_str(&t).unwrap_or_default(), None),
            Body::Layout3d(t) => (Value::Null, Some(Answer::Layout3d(t))),
        }
    }
}

/// 計算の側から戻る結果（呼び出しごと。エラーで止めたらそこまで）
#[derive(Debug, PartialEq)]
pub(crate) struct Response {
    /// 答えた要求の番号（[`Request::id`]。要求が読めなかったときは 0）。画面の側は待っている要求の番号と
    /// 合わない返事を捨てる
    pub id: u32,
    pub results: Vec<Result<(Body, Arrays), CallErr>>,
    pub ms: f64,
    /// 計算の側が始まったときに、同梱の束を取りに行った時間と、展開して置き場に入れた時間 [ms]（束が無ければ 0）
    pub boot: [f64; 2],
    pub files: Files,
}

#[derive(Default)]
struct W(Vec<u8>);

impl W {
    fn u32(&mut self, v: usize) {
        self.0.extend_from_slice(&(v as u32).to_le_bytes());
    }
    fn bytes(&mut self, b: &[u8]) {
        self.u32(b.len());
        self.0.extend_from_slice(b);
    }
    fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn files(&mut self, f: &Files) {
        self.u32(f.len());
        for (p, b) in f {
            self.str(p);
            match b {
                Some(b) => {
                    self.0.push(1);
                    self.bytes(b);
                }
                None => self.0.push(0),
            }
        }
    }
}

struct R<'a>(&'a [u8]);

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.0.len() < n {
            return Err("the message data is truncated".into());
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<usize, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }
    fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let n = self.u32()?;
        Ok(self.take(n)?.to_vec())
    }
    fn str(&mut self) -> Result<String, String> {
        String::from_utf8(self.bytes()?).map_err(|e| e.to_string())
    }
    fn u64(&mut self) -> Result<u64, String> {
        let mut a = [0u8; 8];
        a.copy_from_slice(self.take(8)?);
        Ok(u64::from_le_bytes(a))
    }
    fn f64(&mut self) -> Result<f64, String> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(f64::from_le_bytes(a))
    }
    fn json(&mut self) -> Result<Value, String> {
        let n = self.u32()?;
        serde_json::from_slice(self.take(n)?).map_err(|e| e.to_string())
    }
    fn files(&mut self) -> Result<Files, String> {
        let n = self.u32()?;
        let mut out = Vec::with_capacity(n.min(1 << 16));
        for _ in 0..n {
            let p = self.str()?;
            let b = match self.u8()? {
                0 => None,
                _ => Some(self.bytes()?),
            };
            out.push((p, b));
        }
        Ok(out)
    }
}

impl Request {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut w = W::default();
        w.u32(self.id as usize);
        w.u32(self.threads.map_or(0, |t| t + 1));
        w.u64(self.doc);
        w.u32(self.close.len());
        for d in &self.close {
            w.u64(*d);
        }
        w.u32(self.calls.len());
        for c in &self.calls {
            w.str(&serde_json::to_string(c).unwrap_or_default());
        }
        w.files(&self.files);
        w.0
    }

    pub(crate) fn decode(b: &[u8]) -> Result<Request, String> {
        let mut r = R(b);
        let id = r.u32()? as u32;
        let threads = r.u32()?.checked_sub(1);
        let doc = r.u64()?;
        let n = r.u32()?;
        let mut close = Vec::with_capacity(n.min(1 << 16));
        for _ in 0..n {
            close.push(r.u64()?);
        }
        let n = r.u32()?;
        let mut calls = Vec::with_capacity(n.min(1 << 16));
        for _ in 0..n {
            calls.push(serde_json::from_slice(&r.bytes()?).map_err(|e| e.to_string())?);
        }
        let files = r.files()?;
        Ok(Request {
            id,
            threads,
            doc,
            close,
            calls,
            files,
        })
    }
}

impl Response {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut w = W::default();
        w.u32(self.id as usize);
        w.f64(self.ms);
        for x in self.boot {
            w.f64(x);
        }
        w.u32(self.results.len());
        for x in &self.results {
            match x {
                Ok((v, arrays)) => {
                    w.0.push(match v {
                        Body::Json(_) | Body::Text(_) => JSON,
                        Body::Layout3d(_) => LAYOUT_3D,
                    });
                    match v {
                        Body::Json(v) => w.str(&v.to_string()),
                        Body::Text(t) => w.str(t),
                        Body::Layout3d(t) => w.bytes(&t.to_bytes()),
                    }
                    w.u32(arrays.len());
                    for (name, a) in arrays {
                        w.str(name);
                        w.u32(a.len());
                        for &f in a {
                            w.f64(f);
                        }
                    }
                }
                Err(e) => {
                    w.0.push(0);
                    w.str(&e.message);
                    w.str(e.code.as_deref().unwrap_or(""));
                }
            }
        }
        w.files(&self.files);
        w.0
    }

    pub(crate) fn decode(b: &[u8]) -> Result<Response, String> {
        let mut r = R(b);
        let id = r.u32()? as u32;
        let ms = r.f64()?;
        let boot = [r.f64()?, r.f64()?];
        let n = r.u32()?;
        let mut results = Vec::with_capacity(n.min(1 << 16));
        for _ in 0..n {
            let v = match r.u8()? {
                0 => {
                    let message = r.str()?;
                    let code = Some(r.str()?).filter(|c| !c.is_empty());
                    results.push(Err(CallErr { message, code }));
                    continue;
                }
                LAYOUT_3D => {
                    let n = r.u32()?;
                    Body::Layout3d(Box::new(Layout3d::from_bytes(r.take(n)?)?))
                }
                _ => Body::Json(r.json()?),
            };
            let na = r.u32()?;
            let mut arrays = Vec::with_capacity(na.min(1 << 16));
            for _ in 0..na {
                let name = r.str()?;
                let len = r.u32()?;
                let mut a = Vec::with_capacity(len.min(r.0.len() / 8));
                for _ in 0..len {
                    a.push(r.f64()?);
                }
                arrays.push((name, a));
            }
            results.push(Ok((v, arrays)));
        }
        let files = r.files()?;
        Ok(Response {
            id,
            results,
            ms,
            boot,
            files,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn roundtrip() {
        let q = Request {
            id: 7,
            threads: Some(0),
            doc: 3,
            close: vec![1, u64::MAX],
            calls: vec![
                Call::json("analyze", json!({"cmd": "spot", "x": [1.5, null]})),
                Call::json("info", Value::Null),
                // 型の要求も
                Call::Load(Box::new(lensbench_engine::LoadReq {
                    file: "/uploads/1/a.zmx".into(),
                    state: Some("Wide".into()),
                    ..Default::default()
                })),
                Call::Set {
                    values: vec![("3.t".into(), 2.5)],
                },
            ],
            files: vec![
                ("/uploads/1/a.zmx".into(), Some(b"VERS".to_vec())),
                ("/tmp/x".into(), None),
            ],
        };
        assert_eq!(Request::decode(&q.encode()).unwrap(), q);
        let q2 = Request {
            id: 0,
            threads: None,
            doc: 0,
            close: vec![],
            calls: vec![],
            files: vec![],
        };
        assert_eq!(Request::decode(&q2.encode()).unwrap(), q2);

        let a = Response {
            id: 7,
            results: vec![
                Ok((
                    Body::Json(json!({"ok": true})),
                    vec![("x".into(), vec![1.0, -2.5, f64::MAX])],
                )),
                Err("だめ".into()),
                Err(CallErr::coded("no file", "file.not_found")),
            ],
            ms: 12.5,
            boot: [30.0, 4.5],
            files: vec![("/downloads/a.zmx".into(), Some(vec![0, 255]))],
        };
        let b = a.encode();
        assert_eq!(Response::decode(&b).unwrap(), a);
        // 文のままの結果も、読むと同じ JSON になる
        let t = Response {
            results: vec![Ok((
                Body::of(Answer::Text(r#"{"lenses":[1]}"#.into())).unwrap(),
                Vec::new(),
            ))],
            files: Vec::new(),
            ..a
        };
        let got = Response::decode(&t.encode()).unwrap().results.remove(0);
        assert_eq!(got.unwrap().0.split().0, json!({"lenses": [1]}));
        // 切れたデータはエラー（panic しない）
        for n in 0..b.len() {
            assert!(Response::decode(&b[..n]).is_err());
        }
    }

    /// 3D の図の答えは、Web 版の計算の Web Worker から画面へ渡しても（バイト列にして読んでも）同じ値の型の答えになり、
    /// 画面は JSON を読まない
    #[test]
    fn layout3d_reaches_the_web_page_typed() {
        let root = crate::expect::root();
        let load = lensbench_engine::LoadReq {
            file: root.join("tests/refs/A0/system.zmx"),
            glass_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        };
        let opts = lensbench_engine::LayoutReq {
            plane: lensbench_engine::layout::View::D3,
            ..Default::default()
        };
        let a = lensbench_engine::Session::new()
            .preview(&load, &opts)
            .unwrap();
        assert!(matches!(a, Answer::Layout3d(_)));
        let r = Response {
            id: 1,
            results: vec![Ok((Body::of(a.clone()).unwrap(), Vec::new()))],
            ms: 1.0,
            boot: [0.0; 2],
            files: Vec::new(),
        };
        let b = r.encode();
        let got = Response::decode(&b).unwrap().results.remove(0).unwrap();
        assert_eq!(got.0.split(), (Value::Null, Some(a)));
        // 途中で切れた返事は誤り（panic しない）
        for n in (0..b.len()).step_by(b.len() / 50) {
            assert!(Response::decode(&b[..n]).is_err(), "{n}");
        }
    }
}
