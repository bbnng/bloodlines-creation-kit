//! The recogniser: a small network that says, for each hundredth of a second, how likely each sound
//! of the language is. `tools/voice` has what it was taught with.

use std::sync::OnceLock;

use crate::hear::BANDS;
use crate::words::SOUNDS;

/// Every output is made of every input.
struct Mix {
    inputs: usize,
    outputs: usize,
    /// All outputs of the first input, then of the second, ...
    weights: Vec<f32>,
    base: Vec<f32>,
}

/// Every number is made of its own past and future.
struct Smear {
    width: usize,
    step: usize,
    weights: Vec<f32>,
    base: Vec<f32>,
}

struct Net {
    first: Mix,
    blocks: Vec<(Smear, Mix, Mix)>,
    last: Mix,
    usual: Vec<f32>,
    follows: Vec<f32>,
}

/// How many looks the first part sees at once.
const SEEN: usize = 5;
const COUNT: usize = SOUNDS.len();

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let (a, b) = self.0.split_at(n.min(self.0.len()));
        self.0 = b;
        a
    }
    fn number(&mut self) -> usize {
        self.take(4).iter().rev().fold(0, |n, b| n << 8 | usize::from(*b))
    }
    fn floats(&mut self, n: usize) -> Vec<f32> {
        self.take(n * 4).as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
    }
    /// Rows of whole numbers from -127 to 127, each row with its own size.
    fn rows(&mut self, rows: usize, long: usize) -> Vec<f32> {
        let sizes = self.floats(rows);
        self.take(rows * long).chunks_exact(long).zip(sizes).flat_map(|(row, size)| row.iter().map(move |b| f32::from(b.cast_signed()) * size)).collect()
    }
    fn mix(&mut self, outputs: usize, inputs: usize) -> Mix {
        let rows = self.rows(outputs, inputs);
        let weights = (0..inputs).flat_map(|i| rows.iter().skip(i).step_by(inputs).copied()).collect();
        Mix { inputs, outputs, weights, base: self.floats(outputs) }
    }
}

fn net() -> &'static Net {
    static NET: OnceLock<Net> = OnceLock::new();
    NET.get_or_init(|| {
        let mut r = Reader(include_bytes!("../data/net.bin"));
        let (wide, count) = (r.number(), r.number());
        let first = r.mix(wide, BANDS * SEEN);
        let blocks = (0..count)
            .map(|_| {
                let (step, width) = (r.number(), r.number());
                let smear = Smear { width, step, weights: r.rows(wide, width), base: r.floats(wide) };
                (smear, r.mix(wide * 2, wide), r.mix(wide, wide * 2))
            })
            .collect();
        Net { first, blocks, last: r.mix(COUNT, wide), usual: r.floats(COUNT), follows: r.floats(COUNT * COUNT) }
    })
}

impl Mix {
    fn go(&self, input: &[f32], out: &mut [f32]) {
        out.copy_from_slice(&self.base);
        for (x, column) in input.iter().zip(self.weights.chunks_exact(self.outputs)).filter(|x| *x.0 != 0.0) {
            for (o, w) in out.iter_mut().zip(column) {
                *o += x * w;
            }
        }
    }

    /// For every look; `cut` leaves only what is above zero.
    fn all(&self, input: &[f32], cut: bool) -> Vec<f32> {
        let mut out = vec![0.0; input.len() / self.inputs * self.outputs];
        for (i, o) in input.chunks_exact(self.inputs).zip(out.chunks_exact_mut(self.outputs)) {
            self.go(i, o);
            if cut {
                o.iter_mut().for_each(|v| *v = v.max(0.0));
            }
        }
        out
    }
}

impl Smear {
    fn all(&self, input: &[f32]) -> Vec<f32> {
        let wide = self.base.len();
        let looks = input.len() / wide;
        let mut out: Vec<f32> = Vec::with_capacity(input.len());
        for t in 0..looks {
            let from = out.len();
            out.extend_from_slice(&self.base);
            for k in 0..self.width {
                let Some(at) = (t + k * self.step).checked_sub(self.width / 2 * self.step).filter(|at| *at < looks) else { continue };
                let row = &input[at * wide..(at + 1) * wide];
                for ((o, x), w) in out[from..].iter_mut().zip(row).zip(self.weights.iter().skip(k).step_by(self.width)) {
                    *o += x * w;
                }
            }
        }
        out
    }
}

/// For each look, the logarithm of how likely each sound is.
pub fn likely(bands: &[f32]) -> Vec<[f32; COUNT]> {
    let n = net();
    let looks = bands.len() / BANDS;
    let side = SEEN / 2;
    // the weights of the first part stand by band, then by time
    let mut seen = vec![0.0f32; looks * BANDS * SEEN];
    for (t, out) in seen.chunks_exact_mut(BANDS * SEEN).enumerate() {
        for k in 0..SEEN {
            if let Some(at) = (t + k).checked_sub(side).filter(|at| *at < looks) {
                for band in 0..BANDS {
                    out[band * SEEN + k] = bands[at * BANDS + band];
                }
            }
        }
    }
    let mut x = n.first.all(&seen, true);
    for (smear, up, down) in &n.blocks {
        let more = down.all(&up.all(&smear.all(&x), true), false);
        x.iter_mut().zip(more).for_each(|(x, m)| *x += m);
    }
    let out = n.last.all(&x, false);
    out.as_chunks::<COUNT>()
        .0
        .iter()
        .map(|row| {
            let top = row.iter().copied().fold(f32::MIN, f32::max);
            let sum = top + row.iter().map(|v| (v - top).exp()).sum::<f32>().ln();
            row.map(|v| v - sum)
        })
        .collect()
}

/// The logarithm of how common each sound is.
pub fn usual() -> &'static [f32] {
    &net().usual
}

/// The logarithm of how often sound `b` comes after `a`: at `a * 41 + b`.
pub fn follows() -> &'static [f32] {
    &net().follows
}
