//! What the recogniser sees of a sound: a hundred times a second, how loud it is in 40 bands.

use std::f32::consts::PI;

use crate::audio::Sound;

pub const RATE: u32 = 16_000;
/// Samples from one look to the next.
pub const HOP: usize = 160;
pub const BANDS: usize = 40;
/// Looks a second.
pub const PER_SECOND: f32 = RATE as f32 / HOP as f32;
const WINDOW: usize = 400;
const FFT: usize = 512;

/// The Fourier transform of `FFT` numbers, in place.
fn transform(re: &mut [f32; FFT], im: &mut [f32; FFT], turns: &[(f32, f32)]) {
    let bits = FFT.trailing_zeros();
    for i in 0..FFT {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut half = 1;
    while half < FFT {
        for start in (0..FFT).step_by(half * 2) {
            for k in 0..half {
                let (c, s) = turns[k * (FFT / 2 / half)];
                let (a, b) = (start + k, start + k + half);
                let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        half *= 2;
    }
}

/// The bands of the whole sound, one row of `BANDS` after the other. Each band is seen against its
/// own average, so that neither the loudness nor the microphone matters.
pub fn bands(sound: &Sound) -> Vec<f32> {
    let mut sound = sound.at_rate(RATE);
    let peak = sound.samples.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-4);
    sound.samples.iter_mut().for_each(|s| *s /= peak);
    let turns: Vec<(f32, f32)> = (0..FFT / 2).map(|k| (-2.0 * PI * k as f32 / FFT as f32).sin_cos()).map(|(s, c)| (c, s)).collect();
    let window: Vec<f32> = (0..WINDOW).map(|i| 0.5 - 0.5 * (2.0 * PI * (i as f32 + 0.5) / WINDOW as f32).cos()).collect();
    let mel = |hertz: f32| 1127.0 * (1.0 + hertz / 700.0).ln();
    let (low, high) = (mel(60.0), mel(7600.0));
    let place = |bin: usize| (mel(bin as f32 * RATE as f32 / FFT as f32) - low) / (high - low) * (BANDS + 1) as f32;
    let count = sound.samples.len().div_ceil(HOP);
    let mut out = Vec::with_capacity(count * BANDS);
    for n in 0..count {
        let first = (n * HOP + HOP / 2) as isize - (WINDOW / 2) as isize;
        let (mut re, mut im) = ([0.0f32; FFT], [0.0f32; FFT]);
        let at = |i: isize| if i < 0 { 0.0 } else { sound.samples.get(i as usize).copied().unwrap_or(0.0) };
        for (i, w) in window.iter().enumerate() {
            let i_ = first + i as isize;
            re[i] = (at(i_) - 0.97 * at(i_ - 1)) * w;
        }
        transform(&mut re, &mut im, &turns);
        let mut row = [0.0f32; BANDS];
        for bin in 1..FFT / 2 {
            let p = place(bin);
            if p <= 0.0 || p >= (BANDS + 1) as f32 {
                continue;
            }
            let power = re[bin] * re[bin] + im[bin] * im[bin];
            let (below, share) = (p as usize, p.fract());
            if below >= 1 {
                row[below - 1] += power * (1.0 - share);
            }
            if below < BANDS {
                row[below] += power * share;
            }
        }
        out.extend(row.map(|e| (e + 1e-6).ln()));
    }
    // how loud the loud parts are, so that long pauses do not count
    for band in 0..BANDS {
        let mut all: Vec<f32> = out.iter().skip(band).step_by(BANDS).copied().collect();
        if all.is_empty() {
            break;
        }
        let nth = (all.len() - 1) * 9 / 10;
        let (_, loud, _) = all.select_nth_unstable_by(nth, f32::total_cmp);
        let loud = *loud;
        out.iter_mut().skip(band).step_by(BANDS).for_each(|e| *e = ((*e - loud) / 4.0).max(-3.0));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_is_in_its_band() {
        let mut samples = vec![0.0; 8000];
        samples.extend((0..8000).map(|i| (i as f32 / RATE as f32 * 1000.0 * 2.0 * PI).sin() * 0.3));
        let quiet: Vec<f32> = samples.iter().map(|s| s * 0.1).collect();
        let all = bands(&Sound { rate: RATE, samples });
        assert_eq!(all.len(), 100 * BANDS);
        let row = &all[75 * BANDS..76 * BANDS];
        let (before, silent) = (all[25 * BANDS + 10], row[14]);
        assert!(before < -1.0 && silent > -0.2, "{before} {row:?}");
        let less = bands(&Sound { rate: RATE, samples: quiet });
        assert!((less[75 * BANDS + 14] - silent).abs() < 0.05);
    }
}
