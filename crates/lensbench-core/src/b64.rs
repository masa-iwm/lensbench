//! Base64（RFC 4648、詰め物 `=` つき）。画像や、点の多い数の並びを JSON・HTML の文字列に入れる

const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// 字の値（字でなければ 255）
const V: [u8; 256] = {
    let mut v = [255; 256];
    let mut i = 0;
    while i < 64 {
        v[T[i] as usize] = i as u8;
        i += 1;
    }
    v
};

pub fn encode(b: &[u8]) -> String {
    // 点の多い並びを編集のたびに書くので、3 バイトの組はまとめて変える
    let four = |n: u32| [18, 12, 6, 0].map(|s| T[(n >> s & 63) as usize]);
    let mut o = vec![b'='; b.len().div_ceil(3) * 4];
    let (sets, rest) = b.as_chunks::<3>();
    let (to, _) = o.as_chunks_mut::<4>();
    for ([x, y, z], to) in sets.iter().zip(&mut *to) {
        *to = four(u32::from(*x) << 16 | u32::from(*y) << 8 | u32::from(*z));
    }
    if let (Some(to), false) = (to.last_mut(), rest.is_empty()) {
        let n = (rest.iter().zip([16, 8])).fold(0, |n, (x, s)| n | u32::from(*x) << s);
        to[..=rest.len()].copy_from_slice(&four(n)[..=rest.len()]);
    }
    String::from_utf8(o).unwrap_or_default()
}

/// 読めなければ（字の外・長さが 4 の倍数でない・余りのビットが 0 でない）None
pub fn decode(s: &str) -> Option<Vec<u8>> {
    let s = s.as_bytes();
    if !s.len().is_multiple_of(4) {
        return None;
    }
    let pad = s.iter().rev().take(2).take_while(|c| **c == b'=').count();
    let (sets, rest) = s[..s.len() - pad].as_chunks::<4>();
    let mut o = vec![0; sets.len() * 3];
    // 悪い字の値は 255 なので、合わせた上の 2 ビットに残る
    let mut bad = 0;
    let mut three = |c: [u8; 4]| {
        let v = c.map(|x| V[usize::from(x)]);
        bad |= v[0] | v[1] | v[2] | v[3];
        let n = v.iter().fold(0, |n, x| n << 6 | u32::from(x & 63));
        [(n >> 16) as u8, (n >> 8) as u8, n as u8]
    };
    for (c, to) in sets.iter().zip(o.as_chunks_mut::<3>().0) {
        *to = three(*c);
    }
    if let [c, d, rest @ ..] = rest {
        let b = three([*c, *d, rest.first().copied().unwrap_or(b'A'), b'A']);
        let (head, over) = b.split_at(1 + rest.len());
        if over.iter().any(|x| *x != 0) {
            return None;
        }
        o.extend_from_slice(head);
    }
    (bad < 64).then_some(o)
}
