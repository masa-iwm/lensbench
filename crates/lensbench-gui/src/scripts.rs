//! スクリプトを流す所（[`lensbench_gui_model::script::runner`]）と、窓のつなぎ（アプリ版だけ）: スクリプトがつなぐパイプの serve の
//! 待ち受けを、共通の場（窓の 1 つ目の文書）で始める（[`lensbench_engine::serve::gui::host_scripts`]。serve --gui と同じ場で
//! 親子が逆）

use lensbench_gui_model::script::runner::{self, Pipe, Wake};

/// 画面を描き直す口
pub(crate) fn wake(ctx: &egui::Context) -> Wake {
    let ctx = ctx.clone();
    std::sync::Arc::new(move || ctx.request_repaint())
}

/// 待ち受けを始める（2 度目からは同じパイプ）
pub(crate) fn host() -> Result<Pipe, String> {
    use lensbench_engine::serve::gui::{host_scripts, SCRIPT_PIPE};
    host_scripts(lensbench_engine::global().clone(), None)
        .map(|p| (SCRIPT_PIPE, p))
        .map_err(|e| lensbench_core::i18n::translate(&e.to_string()))
}

/// 窓を閉じるときの片付け: クライアントの一時フォルダーと、Unix のソケットのファイルを消す
pub(crate) fn cleanup() {
    runner::cleanup();
    #[cfg(unix)]
    if let Some(p) = lensbench_engine::serve::gui::script_pipe() {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_gui_model::script::runner::{End, Runner};
    use lensbench_gui_model::script::{lock, Shown};

    /// PC の Python があれば: パネルの裏で流したスクリプトが Client.from_env() で窓の待ち受けにつながり、
    /// shutdown は断られる（窓は残る）
    #[test]
    fn script_connects_to_the_window() {
        // 窓の文書の表（プロセスで 1 つ）に文書を開くので、App の試験と重ねない
        let _g = crate::serve_lock();
        let wake: Wake = std::sync::Arc::new(|| {});
        let mut r = Runner::default();
        let found = loop {
            if let Some(f) = r.python("", &wake) {
                break f;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let Ok((py, _)) = found else {
            eprintln!("no Python; skipped");
            return;
        };
        let dir = std::env::temp_dir().join(format!("lb-scripts-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("hello.py"),
            "# lensbench-arg: --n 3  how many\n# lensbench-env: LB_TEST_ENV yes\nimport sys, os\nfrom lensbench_client import Client, RpcError\nc = Client.from_env()\n\
             print('ping', c.ping() is not None, os.environ.get('LB_TEST_ENV'), sys.argv[1:])\n\
             import lensbench_client\nlensbench_client.progress(0.5, 'half way')\n\
             lensbench_client.table([{'t': 1.0, 'rms': 0.123456789}], 'tab')\n\
             lensbench_client.table([[i, i * 0.5] for i in range(60000)], 'big', ['i', 'h'])\n\
             lensbench_client.figure({'title': 'Merit', 'views': [{'panels': [{'series': \
             [{'name': 'rms', 'points': [[0, 1], [1, float('nan')]]}]}]}]}, 'fig')\n\
             z = sys.argv[-1]\nc.load(z, glass_dirs=[sys.argv[-1] + '/../../../glass'])\n\
             lensbench_client.figure(c.analyze('mtf', figure=True)['figure'], 'mtf')\nlensbench_client.show(z, 'a0')\nd = lensbench_client.show(z, 'a0')\n\
             print('shown', [x['doc'] for x in c.doc_list() if not x.get('default')] == [d])\n\
             print('folders', lensbench_client._gui_folders({}) == {'glass_dirs': ['/g'], 'lens_catalogs': ['/l']}, \
             lensbench_client._gui_folders({'glass_dirs': ['/x']})['glass_dirs'])\n\
             c.close_doc(d)\n\
             try:\n    c.shutdown()\nexcept RpcError as e:\n    print('refused', 'shutdown' in str(e))\n",
        )
        .unwrap();
        assert_eq!(
            r.scripts(dir.to_str().unwrap()).as_ref().unwrap(),
            &["hello.py"]
        );
        assert_eq!(r.form(&dir.join("hello.py")).len(), 2);
        let zmx =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/refs/A0/system.zmx");
        let args = format!(r#"a "b c" "{}""#, zmx.display());
        // 窓のフォルダー（show・connect が開く文書の既定）
        r.folders = serde_json::json!({"glass_dirs": ["/g"], "lens_catalogs": ["/l"]});
        let live = r
            .run(&py, (dir.to_str().unwrap(), "hello.py", &args), host)
            .unwrap();
        let t0 = std::time::Instant::now();
        let mut end = None;
        while end.is_none() && t0.elapsed().as_secs() < 60 {
            end = r.poll().map(|x| x.2);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(r.poll().is_none(), "the end comes only once");
        // 出力を読み終えるまで少し待つ
        std::thread::sleep(std::time::Duration::from_millis(200));
        let run = lock(&live).clone();
        let log: Vec<&str> = run.log.iter().map(|l| l.text.as_str()).collect();
        let log = log.join("\n");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(end, Some(End::Exit(Some(0))), "{log}");
        assert!(
            log.contains("ping True yes ['--n', '3', 'a', 'b c'"),
            "{log}"
        );
        let res = &run.results;
        assert_eq!(res.len(), 4, "{log}");
        assert!(
            matches!(&res[1].shown, Shown::Table { rows, .. } if rows.len() == 60000),
            "{}",
            res[1].name
        );
        assert!(
            matches!(&res[3].shown, Shown::Figure(f) if f.has_content()),
            "{:?}",
            res[3].name
        );
        assert!(
            matches!(&res[0].shown, Shown::Table { columns, rows } if columns == &["t", "rms"] && rows[0] == ["1", "0.123457"]),
            "{:?}",
            res[0]
        );
        assert!(
            matches!(&res[2].shown, Shown::Figure(f) if f.views[0].panels[0].series[0].points[1][1].is_nan()),
            "{:?}",
            res[2]
        );
        assert!(log.contains("shown True"), "{log}");
        assert!(log.contains("folders True ['/x']"), "{log}");
        assert!(log.contains("refused True"), "{log}");
        assert!(
            !log.contains("half way"),
            "the progress line is not logged: {log}"
        );
    }
}
