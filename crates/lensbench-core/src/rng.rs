//! カウンタ式の乱数: 種・光線の番号・出来事の回数・その中の何個目かだけで決まる数。
//!
//! 状態を持たないので、光線をどの順・どのスレッドで追っても同じ光線には同じ数が出る（非順次の追跡の分岐・散乱で
//! 使う。スレッド数で結果が変わらない）。GPU でも同じ式で同じ列が出せる（64 ビットの整数の掛け算・xor・シフトだけ）。
//! 混ぜ方は SplitMix64 の仕上げの関数（暗号用ではない）。

/// 種を持つカウンタ式の乱数
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CounterRng {
    seed: u64,
}

/// SplitMix64 の仕上げ（全単射。1 ビットの違いが全体に広がる）
const fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// 黄金比の 64 ビットの数（SplitMix64 の歩み）
const GAMMA: u64 = 0x9e37_79b9_7f4a_7c15;

impl CounterRng {
    pub const fn new(seed: u64) -> Self {
        CounterRng { seed }
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// 光線 ray の event 回目の出来事の k 個目の 64 ビットの数
    pub const fn bits(&self, ray: u64, event: u32, k: u32) -> u64 {
        let h = mix(self
            .seed
            .wrapping_add(GAMMA.wrapping_mul(ray.wrapping_add(1))));
        mix(h ^ mix(((event as u64) << 32 | k as u64).wrapping_add(GAMMA)))
    }

    /// 光線 ray の event 回目の出来事の k 個目の [0, 1) の一様な数（53 ビット）
    pub fn uniform(&self, ray: u64, event: u32, k: u32) -> f64 {
        (self.bits(ray, event, k) >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// 光線 ray の枝 branch（分かれた枝ごとの印）の event 回目の出来事の k 個目の 64 ビットの数
    pub const fn bits_in(&self, ray: u64, branch: u64, event: u32, k: u32) -> u64 {
        mix(self.bits(ray, event, k) ^ mix(branch.wrapping_add(GAMMA)))
    }

    /// [`Self::bits_in`] の [0, 1) の一様な数（53 ビット）
    pub fn uniform_in(&self, ray: u64, branch: u64, event: u32, k: u32) -> f64 {
        (self.bits_in(ray, branch, event, k) >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// 光線 ray の枝 branch の event 回目の出来事で使う数の列（SplitMix64 の列。散乱の方向のように一度にいくつも要る数）
    pub const fn stream(&self, ray: u64, branch: u64, event: u32) -> Stream {
        Stream {
            state: self.bits_in(ray, branch, event, u32::MAX),
        }
    }

    /// 枝 branch の k 番目の子の枝の印
    pub const fn child(branch: u64, k: u64) -> u64 {
        mix(branch ^ GAMMA.wrapping_mul(k.wrapping_add(1)))
    }
}

/// 数の列（[`CounterRng::stream`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stream {
    state: u64,
}

impl Stream {
    /// 次の 64 ビットの数
    pub fn next_bits(&mut self) -> u64 {
        self.state = self.state.wrapping_add(GAMMA);
        mix(self.state)
    }
    /// 次の [0, 1) の一様な数（53 ビット）
    pub fn next_uniform(&mut self) -> f64 {
        (self.next_bits() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }
}
