//! `lensbench_engine::serve` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_engine::{Bin, Data};
use serde_json::{json, Value};

use lensbench_engine::serve::*;

#[test]
fn msg_roundtrip() {
    let bins = vec![
        Bin::f64("a", vec![1.0, -2.5, f64::NAN]),
        Bin::i32("b", vec![3, -4]),
    ];
    let mut buf = Vec::new();
    write_msg(&mut buf, json!({ "id": 1, "method": "echo" }), &bins).unwrap();
    // 空行は飛ばす
    let mut all = b"\n".to_vec();
    all.extend(&buf);
    all.extend(&buf);
    let mut r = std::io::Cursor::new(all);
    for _ in 0..2 {
        let m = read_msg(&mut r, 1 << 20).unwrap().unwrap().unwrap();
        assert_eq!(m.head["method"], "echo");
        assert_eq!(m.bins.len(), 2);
        assert_eq!(m.bins[1], bins[1]);
        match &m.bins[0].data {
            Data::F64(v) => {
                assert_eq!(v[..2], [1.0, -2.5]);
                assert!(v[2].is_nan());
            }
            _ => panic!(),
        }
    }
    assert!(read_msg(&mut r, 1 << 20).unwrap().is_none());
}

#[test]
fn bin_size_is_limited() {
    let h = |shape: Value| json!({ "bin": [{ "name": "a", "dtype": "<f8", "shape": shape }] });
    assert_eq!(bin_layout(&h(json!([10, 3])), 240).unwrap()[0].3, 240);
    assert!(bin_layout(&h(json!([10, 3])), 239).is_err());
    // 積があふれる形
    assert!(bin_layout(&h(json!([1u64 << 40, 1u64 << 40])), u64::MAX).is_err());
    // 合計で上限を超える
    let two = json!({ "bin": [
        { "name": "a", "dtype": "|u1", "shape": [100] },
        { "name": "b", "dtype": "|u1", "shape": [100] }
    ] });
    assert!(bin_layout(&two, 150).is_err());
    assert!(bin_layout(&two, 200).is_ok());
    // 読むときは確保の前に断る
    let mut r = std::io::Cursor::new(
        serde_json::to_vec(&h(json!([1u64 << 40])))
            .unwrap()
            .into_iter()
            .chain(*b"\n")
            .collect::<Vec<u8>>(),
    );
    assert!(read_msg(&mut r, 1 << 20).unwrap().unwrap().is_err());
}

/// 配列の大きさは相手の言い値なので、届く前に確保しない（前は 16 TiB の確保でプロセスごと落ちた）
#[test]
fn declared_size_is_not_allocated_before_it_arrives() {
    let h = json!({ "bin": [{ "name": "a", "dtype": "|u1", "shape": [1u64 << 44] }] });
    let mut b = serde_json::to_vec(&h).unwrap();
    b.extend(b"\n0123456789");
    let e = read_msg(&mut std::io::Cursor::new(b), u64::MAX)
        .err()
        .unwrap();
    assert_eq!(e.kind(), std::io::ErrorKind::UnexpectedEof);
}

/// 要求の途中で黙った相手は切り、要求の間が空くだけの相手は待つ
#[test]
fn a_stalled_request_is_cut_but_an_idle_connection_is_not() {
    use std::io::{BufReader, Write};
    use std::time::Duration;
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut c = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let s = l.accept().unwrap().0;
    let limit = Duration::from_millis(100);
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut next = || {
        next_msg(&mut r, 1 << 20, |on| {
            s.set_read_timeout(on.then_some(limit))
        })
    };
    let t = std::thread::spawn(move || {
        for _ in 0..2 {
            // 間は上限より長く空ける（空白だけ先に届いても同じ）
            c.write_all(b" ").unwrap();
            std::thread::sleep(3 * limit);
            c.write_all(b"{\"id\": 1}\n").unwrap();
        }
        c.write_all(b"{\"id\": ").unwrap();
        c
    });
    for _ in 0..2 {
        assert_eq!(next().unwrap().unwrap().unwrap().head["id"], 1);
    }
    let e = next().err().unwrap();
    assert_eq!(e.kind(), std::io::ErrorKind::TimedOut, "{e}");
    drop(t.join().unwrap());
}
