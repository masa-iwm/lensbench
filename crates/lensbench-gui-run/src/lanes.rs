//! 1 つの文書の計算の順番待ち: 本体（serve の系の読み込み・表・解析。長い計算は [`Worker`] の中で別の列）と、下書き（レイアウトの図と
//! 開く前の下調べ）の 2 本。図は本体の読み込みと解析を待たずに、書いたばかりの文書から先に出る。
//!
//! 画面は要求（[`Ask`]）を溜めてから渡すので、待っているかは溜めた分（[`Queued`]）も足して答える。返事は、使う物だけを分けて返す
//! （[`Back`]・[`DraftBack`]）。いつ何を頼むかは `lensbench-gui-model` の `doc_core`

use serde_json::Value;

use crate::worker::{Answer, Call, Done, Engine, Tag, Worker};

/// 行き先
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pool {
    Main,
    /// 下書き（カタログと品の要求 [`Tag::catalog`] は、文書によらないカタログの Worker へ）
    Draft,
}

/// 1 つの要求の呼び出し
#[derive(Clone, Debug, PartialEq)]
pub enum Calls {
    One(Call),
    /// 順に（途中の誤りで止まる。空なら何も出さない）
    Each(Vec<Call>),
}

/// 順番待ちに頼むこと
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Calc {
        pool: Pool,
        tag: Tag,
        calls: Calls,
    },
    /// 待っている解析を捨て、回している解析をやめる（[`Worker::drop_queued`]）
    DropQueued,
    /// カードの待っている・回している解析をやめる（ほかのカードの解析は続ける。[`Worker::withdraw`]）
    StopCard(u64),
}

impl Ask {
    /// 出す要求の行き先と印（何も出さないなら None）
    fn sends(&self) -> Option<(Pool, &Tag)> {
        match self {
            Ask::Calc {
                calls: Calls::Each(v),
                ..
            } if v.is_empty() => None,
            Ask::Calc { pool, tag, .. } => Some((*pool, tag)),
            Ask::DropQueued | Ask::StopCard(_) => None,
        }
    }

    /// 本体の系を変える要求
    pub fn changes_system(&self) -> bool {
        matches!(self, Ask::Calc { pool: Pool::Main, tag, .. } if tag.changes_system())
    }
}

/// 溜めたまま、まだ渡していない要求の数
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Queued {
    /// 本体へ
    main: usize,
    /// そのうち解析でも長い計算でもない要求
    core: usize,
    /// そのうち長い計算
    long: usize,
    draft: usize,
    catalog: usize,
}

impl Queued {
    pub fn of<'a>(asks: impl IntoIterator<Item = &'a Ask>) -> Queued {
        let mut n = Queued::default();
        for (pool, tag) in asks.into_iter().filter_map(Ask::sends) {
            match pool {
                Pool::Main => {
                    n.main += 1;
                    n.long += usize::from(tag.long());
                    n.core += usize::from(!tag.long() && !tag.skippable());
                }
                Pool::Draft if tag.catalog() => n.catalog += 1,
                Pool::Draft => n.draft += 1,
            }
        }
        n
    }

    /// カタログの要求がある
    pub fn catalog(&self) -> bool {
        self.catalog > 0
    }
}

/// 本体の返事
pub enum Back {
    /// 状態に入れる
    Take(Done),
    /// ほかの文書のパネルが、比べる相手としてこの文書で回した解析（捨てた物も）
    Compare(Done),
    /// 系が変わって捨てた（値は無い。まだ要るなら、新しい系で頼み直す）
    Dropped(Tag),
    /// 利用者が止めたか、同じカードで頼み直したので捨てた（頼み直さない）
    Withdrawn(Tag),
}

/// 下書きの返事
pub enum DraftBack {
    /// レイアウトの図
    Figure(Value, Option<Answer>),
    /// 開く前の下調べなど
    Other(Done),
}

/// 1 つの文書の順番待ち
pub struct Lanes {
    pub main: Worker,
    pub draft: Worker,
}

impl Lanes {
    /// 計算の場 engine で文書 doc の順番待ちを作る。repaint は返事が届いたときに呼ぶ
    pub fn new(
        engine: &Engine,
        doc: u64,
        repaint: impl Fn() + Clone + Send + Sync + 'static,
    ) -> Lanes {
        Lanes {
            main: Worker::new((engine.clone(), doc), None, repaint.clone()),
            draft: Worker::preview((engine.clone(), doc), repaint),
        }
    }

    /// ask を渡す（カタログの要求は catalog へ）
    pub fn send(&mut self, ask: Ask, catalog: &mut Worker) {
        let (pool, tag, calls) = match ask {
            Ask::DropQueued => return self.main.drop_queued(),
            Ask::StopCard(id) => return self.main.withdraw(|t| *t == Tag::Analyze(id)),
            Ask::Calc { pool, tag, calls } => (pool, tag, calls),
        };
        let w = match pool {
            Pool::Main => &mut self.main,
            Pool::Draft if tag.catalog() => catalog,
            Pool::Draft => &mut self.draft,
        };
        match calls {
            Calls::One(c) => w.send(tag, c),
            Calls::Each(v) => w.send_batch(tag, v),
        }
    }

    /// 本体の返事を待っている
    pub fn busy(&self, q: Queued) -> bool {
        self.pending(q) > 0
    }

    /// 本体の待っている要求の数
    pub fn pending(&self, q: Queued) -> usize {
        self.main.pending() + q.main
    }

    /// 長い計算（最適化など）のほかに待っている
    pub fn busy_short(&self, q: Queued) -> bool {
        self.main.busy_short() || q.main > q.long
    }

    /// 解析でない要求（系の読み込みなど）を待っている
    pub fn busy_core(&self, q: Queued) -> bool {
        self.main.busy_core() || q.core > 0
    }

    /// 下書きを待っている
    pub fn busy_draft(&self, q: Queued) -> bool {
        self.draft.busy() || q.draft > 0
    }

    /// 本体に届いた返事
    pub fn poll(&mut self) -> Option<Back> {
        let d = self.main.poll()?;
        Some(match d.tag {
            Tag::Compare(..) => Back::Compare(d),
            _ if d.withdrawn => Back::Withdrawn(d.tag),
            _ if d.skipped => Back::Dropped(d.tag),
            _ => Back::Take(d),
        })
    }

    /// 下書きに届いた返事。描けなかった図は返さない（理由は、同じ文書を読む本体の方で出る）
    pub fn poll_draft(&mut self) -> Option<DraftBack> {
        loop {
            let mut d = self.draft.poll()?;
            if d.tag != Tag::Preview {
                return Some(DraftBack::Other(d));
            }
            if d.error().is_none() && !d.skipped && !d.replies.is_empty() {
                let typed = d.take_typed();
                return Some(DraftBack::Figure(d.take_first().1, typed));
            }
        }
    }
}

#[cfg(test)]
#[path = "lanes_tests.rs"]
mod tests;
