//! Reading sound files of any usual sort, and writing them as the game takes them.

use std::io::Cursor;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// The endings of files that can be read.
pub const ENDINGS: [&str; 7] = ["wav", "mp3", "ogg", "flac", "m4a", "mp4", "aac"];

/// A sound with one channel.
#[derive(Debug, Clone, Default)]
pub struct Sound {
    pub rate: u32,
    pub samples: Vec<f32>,
}

impl Sound {
    pub fn seconds(&self) -> f32 {
        self.samples.len() as f32 / self.rate.max(1) as f32
    }

    /// Reads a file; `ending` only helps to guess what it is.
    pub fn read(bytes: Vec<u8>, ending: &str) -> Result<Self, String> {
        // the reader of an odd format stumbles over damaged files
        std::panic::catch_unwind(|| Self::decoded(bytes, ending)).unwrap_or_else(|_| Err("This sound is damaged.".into()))
    }

    fn decoded(bytes: Vec<u8>, ending: &str) -> Result<Self, String> {
        let problem = |e: Error| format!("This sound cannot be read: {e}.");
        let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
        let mut hint = Hint::new();
        hint.with_extension(ending);
        let mut reader = symphonia::default::get_probe()
            .probe(&hint, stream, FormatOptions::default(), MetadataOptions::default())
            .map_err(problem)?;
        let track = reader.default_track(TrackType::Audio).ok_or("There is no sound in this file.")?;
        let id = track.id;
        let Some(CodecParameters::Audio(what)) = &track.codec_params else { return Err("There is no sound in this file.".into()) };
        // the game plays what an mp3 begins with too, so the times count from there
        let options = AudioDecoderOptions::default().gapless(false);
        let mut decoder = symphonia::default::get_codecs().make_audio_decoder(what, &options).map_err(problem)?;
        let mut out = Self::default();
        let mut all: Vec<f32> = Vec::new();
        loop {
            let packet = match reader.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => break,
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) if out.samples.is_empty() => return Err(problem(e)),
                Err(_) => break,
            };
            if packet.track_id != id {
                continue;
            }
            match decoder.decode(&packet) {
                Ok(part) => {
                    let channels = part.spec().channels().count().max(1);
                    out.rate = part.spec().rate();
                    part.copy_to_vec_interleaved(&mut all);
                    out.samples.extend(all.chunks_exact(channels).map(|c| c.iter().sum::<f32>() / channels as f32));
                }
                Err(Error::DecodeError(_)) => {}
                Err(e) => return Err(problem(e)),
            }
        }
        if out.samples.is_empty() || out.rate == 0 { Err("There is no sound in this file.".into()) } else { Ok(out) }
    }

    /// The same sound with another number of samples a second.
    pub fn at_rate(&self, rate: u32) -> Self {
        if rate == self.rate || self.samples.is_empty() {
            return Self { rate, samples: self.samples.clone() };
        }
        const SIDE: f64 = 16.0;
        let step = f64::from(self.rate) / f64::from(rate);
        // what the new rate cannot hold is taken out
        let cut = (1.0 / step).min(1.0) * 0.95;
        let reach = SIDE / cut;
        let n = (self.samples.len() as f64 / step) as usize;
        // a table of the filter, fine enough to take the nearest entry
        const FINE: usize = 512;
        let table: Vec<f32> = (0..=(SIDE as usize) * FINE)
            .map(|i| {
                let x = i as f64 / FINE as f64;
                let wave = if i == 0 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
                (wave * (0.5 + 0.5 * (std::f64::consts::PI * x / SIDE).cos()) * cut) as f32
            })
            .collect();
        let samples = (0..n)
            .map(|i| {
                let at = i as f64 * step;
                let first = (at - reach).ceil().max(0.0) as usize;
                let last = ((at + reach) as usize).min(self.samples.len() - 1);
                self.samples[first..=last]
                    .iter()
                    .enumerate()
                    .map(|(j, s)| s * table[(((first + j) as f64 - at).abs() * cut * FINE as f64).min(SIDE * FINE as f64) as usize])
                    .sum()
            })
            .collect();
        Self { rate, samples }
    }

    /// A `.wav` as the game takes it.
    pub fn to_wav(&self) -> Vec<u8> {
        let length = self.samples.len() as u32 * 2;
        let mut out = Vec::with_capacity(44 + length as usize);
        out.extend(b"RIFF");
        out.extend((36 + length).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(self.rate.to_le_bytes());
        out.extend((self.rate * 2).to_le_bytes());
        out.extend(2u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend(length.to_le_bytes());
        out.extend(self.samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_keeps_its_pitch_and_loudness() {
        let tone = |rate: u32, hertz: f32| Sound { rate, samples: (0..rate).map(|i| (i as f32 / rate as f32 * hertz * std::f32::consts::TAU).sin() * 0.5).collect() };
        let loud = |s: &Sound| (s.samples.iter().map(|x| x * x).sum::<f32>() / s.samples.len() as f32).sqrt();
        let low = tone(44_100, 440.0).at_rate(16_000);
        assert_eq!(low.samples.len(), 16_000);
        let crossings = low.samples.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        assert!((438..=441).contains(&crossings), "{crossings}");
        assert!((loud(&low) - 0.3535).abs() < 0.005, "{}", loud(&low));
        // higher than the new rate can hold
        assert!(loud(&tone(44_100, 12_000.0).at_rate(16_000)) < 0.01);

        let back = Sound::read(low.to_wav(), "wav").unwrap();
        assert_eq!((back.rate, back.samples.len()), (16_000, 16_000));
        assert!(back.samples.iter().zip(&low.samples).all(|(a, b)| (a - b).abs() < 1e-3));
        assert!(Sound::read(b"no sound at all".to_vec(), "wav").is_err());
    }
}
