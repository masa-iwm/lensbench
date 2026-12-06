//! 同じ処方の玉を裏返して置いた .zmx を、同じ玉の 2 つの置き方（後の玉は前の玉の処方を `reversed`）として分ける

use serde_json::Value;

/// 玉のブロックの面（source.surfaces）を裏返した面: 面の順を逆に、半径の符号を逆に、厚さ・ガラスは間の順を逆に
/// （最後の面は厚さ・ガラスを持たない）。行で書く面・非球面など、裏返しを欄で書けない面があれば None
#[doc(hidden)]
pub fn reversed_faces(ss: &[Value]) -> Option<Vec<Value>> {
    let n = ss.len();
    if n < 2 {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut f = ss[n - 1 - i].as_object()?.clone();
        // 裏返すと符号の変わる欄（非球面の係数・行・傾きなど）がある面は確かめない
        let flat = |v: &Value| {
            v.as_array()
                .is_some_and(|a| a.iter().all(|x| x.as_f64() == Some(0.0)))
        };
        if f.iter().any(|(k, v)| match k.as_str() {
            "radius" | "t" | "glass" | "semi" | "semi_auto" | "conic" | "coat" | "comment" => false,
            "asph" => !flat(v),
            _ => true,
        }) {
            return None;
        }
        f.remove("t");
        f.remove("glass");
        if let Some(r) = f.get("radius") {
            f.insert("radius".into(), serde_json::json!(-r.as_f64()?));
        }
        if i + 1 < n {
            let g = ss[n - 2 - i].as_object()?;
            for k in ["t", "glass"] {
                if let Some(v) = g.get(k) {
                    f.insert(k.into(), v.clone());
                }
            }
        }
        out.push(Value::Object(f));
    }
    Some(out)
}

/// blocks のうち、前の玉を裏返した処方の玉（面の欄が前の玉を裏返したものとそろい、面の操作・上書き・置き方の無いもの）を、
/// 前の玉の処方で `reversed` にしたブロックに替える。替えたものがあれば true。値まで同じ系になるかは呼び手が確かめる
pub fn merge_reversed(blocks: &mut [Value]) -> bool {
    let mut changed = false;
    for b in 0..blocks.len() {
        let plain = blocks[b]["type"] == "lens"
            && blocks[b].as_object().is_some_and(|o| {
                o.keys()
                    .all(|k| matches!(k.as_str(), "type" | "id" | "source"))
            });
        let Some(ss) = blocks[b]["source"]["surfaces"].as_array().filter(|_| plain) else {
            continue;
        };
        let ss = ss.clone();
        let src = (0..b).find_map(|a| {
            let x = &blocks[a];
            if x["type"] != "lens" || x["reversed"] == true {
                return None;
            }
            let fs = x["source"]["surfaces"].as_array()?;
            (reversed_faces(fs)? == ss && fs != &ss).then(|| x["source"].clone())
        });
        if let Some(src) = src {
            blocks[b]["source"] = src;
            blocks[b]["reversed"] = Value::Bool(true);
            changed = true;
        }
    }
    changed
}
