//! ブラウザに残す写しの順番: 置き場の変更をどこまで写したか、写せなかったファイル、全部を消す頼みを持ち、次にすることを
//! 1 つずつ決める（前の分が終わるまで次を始めない）。ブラウザには触らない（試験できるように分けた）。

use std::collections::BTreeMap;

/// 残すファイルの変更: パスと中身（消したなら None）
pub type Changes = BTreeMap<String, Option<Vec<u8>>>;

/// 次にすること
#[derive(Debug, PartialEq, Eq)]
pub enum Job {
    /// 残した物を全部消す
    Clear,
    /// files を写す。前に写せなかったファイル again も、今の中身でもう一度写す
    Put { files: Changes, again: Vec<String> },
}

/// 写しの順番
#[derive(Debug, Default)]
pub struct KeepQueue {
    /// この版までの変更は写し始めた（[`KeepQueue::start`] の前は無し）
    seen: Option<u64>,
    /// 写している・消している最中
    running: bool,
    /// 全部を消す頼みがある
    clear: bool,
    /// 写せていないファイルと理由
    failed: BTreeMap<String, String>,
}

impl KeepQueue {
    /// 版 now より後の変更から写す
    pub fn start(&mut self, now: u64) {
        self.seen = Some(now);
    }

    /// 残した物を全部消す。版 now までの変更（置き場から消した分）は写さない
    pub fn clear(&mut self, now: u64) {
        self.seen = Some(now);
        self.clear = true;
        self.failed.clear();
    }

    /// いまの版が now のとき、次にすること（済んだら [`KeepQueue::put_done`]・[`KeepQueue::clear_done`] を呼ぶ）。
    /// changes は、ある版より後に変わった残すファイル。それが無い変更（作業のファイルなど）では、写せなかった
    /// ファイル（大きいことが多い）を書き直さない
    pub fn next(&mut self, now: u64, changes: impl FnOnce(u64) -> Changes) -> Option<Job> {
        let since = self.seen?;
        if self.running {
            return None;
        }
        if self.clear {
            self.running = true;
            self.clear = false;
            return Some(Job::Clear);
        }
        if now == since {
            return None;
        }
        self.seen = Some(now);
        let files = changes(since);
        if files.is_empty() {
            return None;
        }
        self.running = true;
        let again = self.failed.keys().filter(|p| !files.contains_key(*p));
        let again = again.cloned().collect();
        Some(Job::Put { files, again })
    }

    /// 写し終えた。failed は写せなかったファイルと理由（前に写せなかった物も写し直しているので、これが全部）
    pub fn put_done(&mut self, failed: BTreeMap<String, String>) {
        self.running = false;
        // 写している間に全部を消したなら、写し直す物は無い
        if !self.clear {
            self.failed = failed;
        }
    }

    /// 消し終えた
    pub fn clear_done(&mut self) {
        self.running = false;
    }

    /// 写せていないファイルと理由
    pub fn failed(&self) -> &BTreeMap<String, String> {
        &self.failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(paths: &[&str]) -> Changes {
        let one = |p: &&str| (p.to_string(), Some(vec![1]));
        paths.iter().map(one).collect()
    }

    fn put(paths: &[&str], again: &[&str]) -> Option<Job> {
        let again = again.iter().map(|s| s.to_string()).collect();
        Some(Job::Put {
            files: files(paths),
            again,
        })
    }

    fn bad(p: &str) -> BTreeMap<String, String> {
        [(p.to_string(), "full".to_string())].into()
    }

    /// 写している間の変更は、終わってから続きを写す
    #[test]
    fn one_job_at_a_time() {
        let mut q = KeepQueue::default();
        let none = |_| unreachable!();
        assert_eq!(q.next(3, none), None, "before the kept files are read");
        q.start(3);
        assert_eq!(q.next(3, none), None);
        let since = |want| {
            move |v| {
                assert_eq!(v, want);
                files(&["/user/a"])
            }
        };
        assert_eq!(q.next(5, since(3)), put(&["/user/a"], &[]));
        assert_eq!(q.next(6, none), None, "still writing");
        q.put_done(BTreeMap::new());
        assert_eq!(q.next(6, since(5)), put(&["/user/a"], &[]));
        q.put_done(BTreeMap::new());
        assert_eq!(q.next(6, none), None);
    }

    /// 写せなかったファイルは、残すファイルが次に変わったときだけもう一度写す（ほかの変更では書き直さない）
    #[test]
    fn failed_files_are_tried_again_with_the_next_kept_change() {
        let mut q = KeepQueue::default();
        q.start(0);
        assert_eq!(q.next(1, |_| files(&["/user/a"])), put(&["/user/a"], &[]));
        q.put_done(bad("/user/a"));
        for now in 1..10 {
            assert_eq!(q.next(now, |_| Changes::new()), None);
        }
        assert_eq!(*q.failed(), bad("/user/a"), "still told");
        let next = q.next(10, |_| files(&["/user/b"]));
        assert_eq!(next, put(&["/user/b"], &["/user/a"]));
        q.put_done(bad("/user/a"));
        // そのファイルを消したら、消すだけ
        let gone: Changes = [("/user/a".to_string(), None)].into();
        let next = q.next(11, |_| gone.clone());
        let (files, again) = (gone, Vec::new());
        assert_eq!(next, Some(Job::Put { files, again }));
        q.put_done(BTreeMap::new());
        assert!(q.failed().is_empty());
    }

    /// 写している間に全部を消したら、写し終えてから消す。その後に書いた物は消した後に写す
    #[test]
    fn clearing_waits_for_the_write() {
        let mut q = KeepQueue::default();
        q.start(0);
        q.next(1, |_| files(&["/user/a"]));
        q.clear(4);
        assert_eq!(q.next(5, |_| unreachable!()), None);
        q.put_done(bad("/user/a"));
        assert!(q.failed().is_empty());
        assert_eq!(q.next(5, |_| unreachable!()), Some(Job::Clear));
        assert_eq!(q.next(5, |_| unreachable!()), None);
        q.clear_done();
        let next = q.next(5, |since| {
            assert_eq!(since, 4);
            files(&["/user/b"])
        });
        assert_eq!(next, put(&["/user/b"], &[]));
    }
}
