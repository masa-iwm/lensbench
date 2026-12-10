//! 欄の値の書き換え: 文書（組合せ）を書き換えるウィジェットは組合せの下書きを変え、描いた後に変わった所だけを
//! 書き換え（lensbench-combo の [`Edit`]）として [`Msg::Edit`] に出す（[`stage`]）。当てるのは [`App::update`]

use super::*;
pub(crate) use lensbench_combo::edit::*;

/// 組合せを書き換えるウィジェット f を描く: f が組合せを変えたら、変えた所を [`Msg::Edit`] として msgs に足し、
/// 組合せは描く前に戻す（当てるのは [`App::update`]）
pub(super) fn stage<R>(
    combo: &mut Combo,
    msgs: &mut Vec<Msg>,
    f: impl FnOnce(&mut Combo) -> R,
) -> R {
    let before = combo.clone();
    let r = f(combo);
    unstage(before, combo, msgs);
    r
}

/// [`stage`] の後半: before から変わっていれば、変えた所を [`Msg::Edit`] として msgs に足し、組合せを before に戻す
/// （組合せの外の状態も一緒に渡すウィジェットのため）
pub(super) fn unstage(before: Combo, combo: &mut Combo, msgs: &mut Vec<Msg>) {
    if let Some(e) = Edit::between(&before, combo) {
        msgs.push(Msg::Edit(e));
        *combo = before;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Combo {
        let mut c = Combo::default();
        c.insert_plane(0);
        c.insert_plane(1);
        c
    }

    /// 書き換えは変わった所だけで、当てると同じ組合せになる
    #[test]
    fn edit_carries_only_the_change_and_reapplies() {
        let a = sample();
        let mut b = a.clone();
        b.set_lead_dia(7.5);
        b.sys.fields.points[1][1] = 3.0;
        let e = Edit::between(&a, &b).expect("changed");
        assert_eq!(e.ops.len(), 2, "{e:?}");
        assert!(e
            .ops
            .iter()
            .all(|o| o.value.as_ref().is_some_and(Value::is_number)));
        let mut c = a.clone();
        e.apply(&mut c).unwrap();
        assert_eq!(c, b);
        assert!(Edit::between(&a, &a).is_none());
    }

    /// 並びの長さ・鍵の有無が変わる書き換え（要素を足す・消す、書かない鍵）も当てられ、JSON を通しても同じ
    #[test]
    fn edit_resizes_lists_and_round_trips_through_json() {
        let a = sample();
        let mut b = a.clone();
        b.remove_elem(0);
        b.sys.wavelengths.push(crate::sysset::Wave::um(0.7));
        b.set_front_air(Some(1.25));
        b.sys.floating_clip = false;
        let e = Edit::between(&a, &b).expect("changed");
        let e: Edit = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        let mut c = a.clone();
        e.apply(&mut c).unwrap();
        assert_eq!(c, b);
        // 戻す向きも
        let back = Edit::between(&b, &a).unwrap();
        back.apply(&mut c).unwrap();
        assert_eq!(c, a);
    }

    /// 場所の無い書き換えは誤りで、組合せは変えない
    #[test]
    fn edit_to_a_missing_place_is_refused() {
        let a = sample();
        let e = Edit {
            ops: vec![Op {
                path: vec![
                    Seg::Key("picks".into()),
                    Seg::Index(9),
                    Seg::Key("t".into()),
                ],
                value: Some(json!(1.0)),
            }],
        };
        let mut c = a.clone();
        assert!(e.apply(&mut c).is_err());
        assert_eq!(c, a);
    }

    /// stage: 変えたウィジェットは書き換えを出し、組合せは描く前のまま
    #[test]
    fn stage_turns_widget_changes_into_messages() {
        let mut c = sample();
        let before = c.clone();
        let mut msgs = Vec::new();
        let r = stage(&mut c, &mut msgs, |c| {
            *c.stop_gap_mut() = 4.0;
            7
        });
        assert_eq!(r, 7);
        assert_eq!(c, before);
        let [Msg::Edit(e)] = msgs.as_slice() else {
            panic!("{msgs:?}");
        };
        e.apply(&mut c).unwrap();
        assert_eq!(c.stop_gap(), 4.0);
        // 変えなければ何も出さない
        let mut msgs = Vec::new();
        stage(&mut c, &mut msgs, |_| ());
        assert!(msgs.is_empty());
    }
}
