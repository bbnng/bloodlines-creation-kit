//! From what was heard to the file that moves a character's mouth.

use bck_formats::lip::{Caption, LipFile, Phoneme, Word as LipWord};

use crate::listen::Heard;
use crate::words::{SOUNDS, without_notes};

/// The mouth opens a little before one hears it.
const LEAD: f32 = 0.03;

/// The game's code for a sound: its letter in the phonetic alphabet. Sounds of two parts are two
/// shapes of the mouth, the first for so much of the time.
fn code(sound: &str) -> (u16, Option<(u16, &'static str, f32)>) {
    let one = match sound {
        "aa" => 593,
        "ae" => 230,
        "ah" => 652,
        "ao" => 596,
        "aw" => return (593, Some((117, "uw", 0.6))),
        "ay" => return (593, Some((618, "ih", 0.6))),
        "ch" => 679,
        "dh" => 240,
        "eh" => 603,
        "er" => 602,
        "ey" => 101,
        "hh" => 104,
        "ih" => 618,
        "iy" => 105,
        "jh" => 676,
        "ng" => 331,
        "ow" => 111,
        "oy" => return (596, Some((618, "ih", 0.6))),
        "r" => 633,
        "sh" => 643,
        "th" => 952,
        "uh" => 650,
        "uw" => 117,
        "y" => 106,
        "zh" => 658,
        "ax" => 601,
        // the others are their own letter
        one => u16::from(one.as_bytes().first().copied().unwrap_or(b'_')),
    };
    (one, None)
}

/// The file for a sound. `text` is also its subtitle.
pub fn lip_file(heard: &Heard, text: &str, speaker: &str) -> LipFile {
    let early = |t: f32| (t - LEAD).max(0.0);
    let words: Vec<LipWord> = heard
        .words
        .iter()
        .map(|w| {
            let mut phonemes = Vec::new();
            for s in &w.said {
                let name = SOUNDS[usize::from(s.sound)];
                let (start, end) = (early(s.start), early(s.end));
                let (first, second) = code(name);
                let turn = second.map_or(end, |(_, _, share)| start + (end - start) * share);
                phonemes.push(Phoneme { code: first, name: name.into(), start, end: turn });
                if let Some((code, name, _)) = second {
                    phonemes.push(Phoneme { code, name: name.into(), start: turn, end });
                }
            }
            LipWord { text: w.text.clone(), start: early(w.start()), end: early(w.end()), phonemes }
        })
        .collect();
    let text = without_notes(text);
    let (start, end) = (words.first().map_or(0.0, |w| w.start), words.last().map_or(heard.seconds, |w| w.end));
    let captions = if text.is_empty() { Vec::new() } else { vec![Caption { language: "english".into(), text: text.clone(), start, end }] };
    LipFile { text, words, captions, duck: true, speaker: speaker.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listen::{Said, Word};

    #[test]
    fn two_shapes_for_a_sound_of_two_parts() {
        let at = |s: &str| SOUNDS.iter().position(|x| *x == s).unwrap() as u8;
        let said = vec![Said { sound: at("hh"), start: 0.01, end: 0.13 }, Said { sound: at("ay"), start: 0.13, end: 0.43 }];
        let heard = Heard { words: vec![Word { text: "Hi".into(), said }], by_text: true, fit: 0.0, seconds: 1.0 };
        let file = lip_file(&heard, "[happy]Hi!", "Jack");
        let got: Vec<(u16, i32, i32)> = file.words[0].phonemes.iter().map(|p| (p.code, (p.start * 100.0).round() as i32, (p.end * 100.0).round() as i32)).collect();
        assert_eq!(got, [(104, 0, 10), (593, 10, 28), (618, 28, 40)]);
        assert_eq!((file.captions[0].text.as_str(), file.speaker.as_str()), ("Hi!", "Jack"));
        assert!(LipFile::parse(&file.write()).is_some());
        assert_eq!((code("b").0, code("w").0, code("z").0), (98, 119, 122));
    }
}
