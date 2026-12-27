//! `lensbench_core::zpl` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::error::{Error, Result};

use lensbench_core::zpl::*;

#[test]
fn first_problem_names_the_line_that_does_not_parse() {
    let p = Program::parse("x = 1\nSOLVERETURN (x +\nSOLVERETURN x").unwrap();
    let e = p.first_problem().unwrap();
    assert!(e.contains('2'), "{e}");
    assert_eq!(
        Program::parse("x = 1\nSOLVERETURN x")
            .unwrap()
            .first_problem(),
        None
    );
    // 飛び先の無い GOTO も
    assert!(Program::parse("GOTO nowhere")
        .unwrap()
        .first_problem()
        .is_some());
}

fn run(src: &str) -> Result<Option<f64>> {
    Program::parse(src)?.run(&mut NoHost, &mut Vars::default())
}
fn val(src: &str) -> f64 {
    run(src).unwrap().unwrap()
}

#[test]
fn arithmetic_and_precedence() {
    assert_eq!(val("SOLVERETURN 1 + 2 * 3"), 7.0);
    assert_eq!(val("SOLVERETURN (1 + 2) * 3"), 9.0);
    assert_eq!(val("SOLVERETURN 8 / 4 / 2"), 1.0);
    assert_eq!(val("SOLVERETURN 1 - 2 - 3"), -4.0);
    assert_eq!(val("SOLVERETURN -2 * -3"), 6.0);
    assert_eq!(val("SOLVERETURN 1.5e2 + .5"), 150.5);
    assert_eq!(val("SOLVERETURN 1 + 1 == 2"), 1.0);
    // 比較・論理は同じ順位で左から（OpticStudio 26.1.1 の値）
    assert_eq!(val("SOLVERETURN 1 < 2 & 3 > 4"), 0.0);
    assert_eq!(val("SOLVERETURN 1 | 0 & 0"), 0.0);
    assert_eq!(val("SOLVERETURN 0 & 0 == 0"), 1.0);
    assert_eq!(val("SOLVERETURN 0 == 0 & 0"), 0.0);
    assert_eq!(val("SOLVERETURN 1 | 0 == 0"), 0.0);
    assert_eq!(val("SOLVERETURN 1 | 1 ^ 1"), 0.0);
    assert_eq!(val("SOLVERETURN 1 ^ 1 | 1"), 1.0);
    assert_eq!(val("SOLVERETURN 0 & 2 < 3"), 1.0);
    assert_eq!(val("SOLVERETURN 3 > 2 > 1"), 0.0);
    assert_eq!(val("SOLVERETURN 1 + 1 ^ 1"), 0.0);
    assert_eq!(val("SOLVERETURN 2 == 2 + 1"), 0.0);
    assert_eq!(val("SOLVERETURN !0 + 1"), 2.0);
    assert_eq!(val("SOLVERETURN !1 == 0"), 1.0);
    assert_eq!(val("SOLVERETURN 2 & 3"), 1.0);
    assert_eq!(val("SOLVERETURN 1 ^ 1"), 0.0); // 排他的論理和
    assert_eq!(val("SOLVERETURN 0 | 2"), 1.0);
    assert_eq!(val("SOLVERETURN !0"), 1.0);
    assert!(run("SOLVERETURN 3 <> 3").is_err());
}

#[test]
fn functions() {
    assert_eq!(val("SOLVERETURN SQRT(16) + ABSO(-1)"), 5.0);
    assert_eq!(val("SOLVERETURN POWR(-2, 3)"), 8.0);
    assert_eq!(val("SOLVERETURN INTE(-2.7)"), -3.0);
    assert_eq!(val("SOLVERETURN INTE(2.7)"), 2.0);
    assert_eq!(val("SOLVERETURN SIGN(0) + SIGN(-3) * 10"), -10.0);
    assert_eq!(val("SOLVERETURN ATAN(1) * 4"), std::f64::consts::PI);
    assert_eq!(val("SOLVERETURN EXPT(2)"), 100.0);
    // 範囲外の引数・0 での割り算（OpticStudio 26.1.1 の値）
    assert_eq!(val("SOLVERETURN SQRT(-4) + 10"), 6.0);
    assert_eq!(val("SOLVERETURN LOGE(0) + 10"), 10.0);
    assert_eq!(val("SOLVERETURN LOGT(-1) + 7"), 6.0);
    assert_eq!(val("SOLVERETURN ACOS(2) + 7"), 7.0);
    assert!(val("SOLVERETURN ASIN(2) + 7").is_nan());
    assert_eq!(val("SOLVERETURN 5 + 1 / 0"), 5.0);
    assert!(matches!(
        run("SOLVERETURN FOOB(1)"),
        Err(Error::NotImplemented(_))
    ));
}

#[test]
fn variables_comments_case() {
    let src = "! 注釈\nrem 注釈\nx = 2 # 行の途中の注釈\nY = X * 3\nname$ = \"a#b\" + \"c\"\nSolveReturn y";
    assert_eq!(val(src), 6.0);
    assert!(run("SOLVERETURN undefined + 1").is_err());
    assert!(run("x = 6 ! 注釈ではない\nSOLVERETURN x").is_err());
    assert!(run("x = \"a\"").is_err());
}

#[test]
fn if_blocks() {
    let src = "x = 3\nIF (x > 2)\n  IF x > 5\n    y = 1\n  ELSE\n    y = 2\n  ENDIF\nELSE\n  y = 3\nENDIF\nSOLVERETURN y";
    assert_eq!(val(src), 2.0);
    assert_eq!(val("x = 0\nIF x THEN x = 5\nSOLVERETURN x"), 0.0);
    assert_eq!(
        val("x = 1\nSOLVERETURN x\nIF x == 1 THEN SOLVERETURN 7"),
        7.0
    );
    assert_eq!(val("y = 1\nIF y THEN y = 4\nSOLVERETURN y"), 4.0);
    assert!(run("IF 1\nx = 1").is_ok()); // 閉じていない IF は走らせても困らない
    assert!(run("ENDIF").is_err());
}

#[test]
fn for_loops() {
    assert_eq!(
        val("s = 0\nFOR i, 1, 10, 1\ns = s + i\nNEXT\nSOLVERETURN s"),
        55.0
    );
    assert_eq!(
        val("s = 0\nFOR i, 10, 1, -3\ns = s + i\nNEXT i\nSOLVERETURN s"),
        22.0
    ); // 10 7 4 1
    assert_eq!(
        val("s = 0\nFOR i, 5, 5, -1\ns = s + 1\nNEXT\nSOLVERETURN s"),
        1.0
    );
    // 終わりは始めに 1 回だけ評価する
    assert_eq!(
        val("n = 3\ns = 0\nFOR i, 1, n, 1\nn = 10\ns = s + 1\nNEXT\nSOLVERETURN s"),
        3.0
    );
    assert_eq!(
        val("s = 0\nFOR i, 1, 3, 1\nFOR j, 1, 2, 1\ns = s + 1\nNEXT\nNEXT\nSOLVERETURN s"),
        6.0
    );
    assert_eq!(val("FOR i, 1, 3, 1\nNEXT\nSOLVERETURN i"), 4.0);
    assert_eq!(val("FOR i, 3, 1, -1\nNEXT\nSOLVERETURN i"), 0.0);
    // 増分の向きが逆・0 はエラー（OpticStudio は値が入らない）
    assert!(run("FOR i, 1, 3, -1\nNEXT\nSOLVERETURN 1").is_err());
    assert!(run("FOR i, 3, 1, 1\nNEXT\nSOLVERETURN 1").is_err());
    assert!(run("FOR i, 1, 3, 0\nNEXT\nSOLVERETURN 1").is_err());
}

#[test]
fn goto_gosub_end() {
    assert_eq!(
        val("x = 0\nLABEL 1\nx = x + 1\nIF x < 5 THEN GOTO 1\nSOLVERETURN x"),
        5.0
    );
    assert!(run("IF 1 THEN IF 1 THEN x = 1").is_err());
    let src = "x = 0\nLABEL top\nx = x + 1\nIF (x < 5)\nGOTO top\nENDIF\nGOSUB twice\nSOLVERETURN x\nEND\nSUB twice\nx = x * 2\nRETURN";
    assert_eq!(val(src), 10.0);
    // END なしで SUB に流れ込むと終わる
    assert_eq!(
        val("x = 1\nSOLVERETURN x\nSUB a\nx = 5\nSOLVERETURN x\nRETURN"),
        1.0
    );
    assert!(run("GOTO nowhere").is_err());
    assert_eq!(run("x = 1").unwrap(), None);
    assert_eq!(
        Program::parse("x = 1")
            .unwrap()
            .solve(&mut NoHost)
            .unwrap()
            .value,
        None
    );
}

#[test]
fn last_solvereturn_wins_and_print_ignored() {
    assert_eq!(val("SOLVERETURN 1\nPRINT \"x\", 3\nSOLVERETURN 2"), 2.0);
}

#[test]
fn host_functions_and_commands() {
    struct H(f64);
    impl Host for H {
        fn function(&mut self, name: &str, a: &[Value]) -> Option<Result<Value>> {
            (name == "CURV").then(|| Ok(Value::Num(self.0 * a[0].num(0).unwrap())))
        }
        fn command(&mut self, name: &str, a: &[Value]) -> Option<Result<Flow>> {
            match name {
                "SETX" => {
                    self.0 = a[0].num(0).unwrap();
                    Some(Ok(Flow::Go))
                }
                "STOPNOW" => Some(Ok(Flow::Abort("止める".into()))),
                _ => None,
            }
        }
    }
    let p = Program::parse("SETX 3\nSOLVERETURN curv(2)").unwrap();
    assert_eq!(p.solve(&mut H(1.0)).unwrap().value, Some(6.0));
    // Abort: それまでの SOLVERETURN があっても値を変えない
    let p = Program::parse("SOLVERETURN 1\nSTOPNOW\nSOLVERETURN 2").unwrap();
    assert_eq!(p.solve(&mut H(1.0)).unwrap().value, None);
    assert!(matches!(
        Program::parse("RAYTRACE 0, 1, 0, 1")
            .unwrap()
            .solve(&mut H(1.0)),
        Err(Error::NotImplemented(_))
    ));
}

/// ソルブとしての結果（OpticStudio 26.1.1 と同じ扱い）
#[test]
fn solve_outcome_like_opticstudio() {
    let out = |src: &str| {
        Program::parse(src)
            .unwrap()
            .solve(&mut NoHost)
            .unwrap()
            .value
    };
    // 途中のエラー: それまでの値、なければ 0
    assert_eq!(out("SOLVERETURN 7\nx = undefinedvar"), Some(7.0));
    assert_eq!(out("x = undefinedvar\nSOLVERETURN 7"), Some(0.0));
    assert_eq!(out("SOLVERETURN 7\nx = 3 <> 2"), Some(7.0));
    assert_eq!(out("SOLVERETURN 7\nx = 6 ! note"), Some(7.0));
    assert_eq!(out("SOLVERETURN 3\nEND\nSOLVERETURN 4"), Some(3.0));
    // 値を変えない: SOLVERETURN なし、FOR の増分の向きが逆、値が NaN
    assert_eq!(out("x = 1"), None);
    assert_eq!(
        out("s = 0\nFOR i, 1, 3, -1\ns = s + 1\nNEXT\nSOLVERETURN 100 + s"),
        None
    );
    assert_eq!(out("SOLVERETURN ASIN(2) + 7"), None);
    // GOTO で FOR を抜ける
    assert_eq!(
        out("FOR i, 1, 3, 1\nIF i == 2 THEN GOTO 9\nNEXT\nLABEL 9\nSOLVERETURN 100 + i"),
        Some(102.0)
    );
}

#[test]
fn infinite_loop_stops() {
    assert!(run("LABEL 1\nGOTO 1").is_err());
}

/// 大文字にすると長さの変わる字（ŉ → ʼN など）の名前が THEN の前にあっても、文の始めがずれない
#[test]
fn then_after_letters_that_grow_in_upper_case() {
    for w in ["ß", "ŉŉŉ", "ﬃﬃ", "ı"] {
        let src = format!("{w} = 1\nIF {w} == 1 THEN SOLVERETURN 5");
        assert_eq!(val(&src), 5.0, "{w}");
    }
}

/// 倍々に伸びる文字列はメモリを使い切る前に止まる
#[test]
fn doubling_strings_stop() {
    let e = run("a$ = \"xxxxxxxx\"\nLABEL 1\na$ = a$ + a$\nGOTO 1").unwrap_err();
    assert!(e.to_string().contains("a string longer than"), "{e}");
}
