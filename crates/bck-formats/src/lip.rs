//! `.lip` files: what is said in a sound, when each sound of the language comes, and the subtitle.
//!
//! The game takes the mouth from the phonemes alone (their code, start and end). The rest is for
//! people and for the subtitles of voices outside of conversations.

/// The game copies the text and each subtitle into 2048 bytes without looking at the length.
const MOST: usize = 1000;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Phoneme {
    pub code: u16,
    pub name: String,
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Word {
    pub text: String,
    pub start: f32,
    pub end: f32,
    pub phonemes: Vec<Phoneme>,
}

/// A subtitle: its language, what it says, and from when to when.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Caption {
    pub language: String,
    pub text: String,
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LipFile {
    pub text: String,
    pub words: Vec<Word>,
    pub captions: Vec<Caption>,
    /// Whether other sounds get quieter meanwhile.
    pub duck: bool,
    pub speaker: String,
}

/// Reads as the game does: words between blanks, and subtitles by their length.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn word(&mut self) -> Option<String> {
        let blank = |b: &u8| *b <= b' ';
        self.at += self.bytes[self.at..].iter().take_while(|b| blank(b)).count();
        let long = self.bytes[self.at..].iter().take_while(|b| !blank(b)).count();
        let word = letters(&self.bytes[self.at..self.at + long]);
        self.at += long;
        (long > 0).then_some(word)
    }

    fn number(&mut self) -> Option<f32> {
        self.word()?.parse().ok()
    }

    fn rest_of_line(&mut self) -> String {
        let long = self.bytes[self.at..].iter().take_while(|b| **b != b'\n').count();
        let line = letters(&self.bytes[self.at..self.at + long]);
        self.at += long;
        line.trim().to_owned()
    }

    fn subtitle(&mut self) -> Option<Caption> {
        let wide = self.word()?.eq_ignore_ascii_case("unicode");
        let long: usize = self.word()?.parse().ok()?;
        let from = self.at + 1;
        self.at = (from + long).min(self.bytes.len());
        let mut times = self.number().zip(self.number());
        let mut to = from + long;
        if times.is_none() {
            // the length is wrong: such a file was changed by hand, and the times end the line
            self.at = from.min(self.bytes.len());
            let line = from + self.bytes[self.at..].windows(2).take_while(|w| *w != b"\r\n").count();
            let blanks: Vec<usize> = (from..line).filter(|i| self.bytes[*i] == b' ' && self.bytes.get(i + 1).is_some_and(u8::is_ascii_digit)).collect();
            to = *blanks.get(blanks.len().checked_sub(2)?)?;
            self.at = to;
            times = self.number().zip(self.number());
        }
        let bytes = self.bytes.get(from..to)?;
        let text = if wide {
            let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units)
        } else {
            letters(bytes)
        };
        let text = text.trim_matches('\0').trim();
        let text = text.strip_prefix('"').unwrap_or(text);
        let text = text.strip_suffix('"').unwrap_or(text).to_owned();
        let (start, end) = times?;
        Some(Caption { language: String::new(), text, start, end })
    }
}

/// The game's files use the letters of Windows' western alphabet.
fn letters(bytes: &[u8]) -> String {
    bytes.iter().map(|b| if (0x91..=0x94).contains(b) { ['\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}'][usize::from(b - 0x91)] } else { char::from(*b) }).collect()
}

impl LipFile {
    /// `None` if the game would not read it either.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let mut r = Reader { bytes, at: 0 };
        let mut out = Self { duck: true, ..Self::default() };
        if !r.word()?.eq_ignore_ascii_case("version") || !(1.0..=1.2).contains(&r.number()?) {
            return None;
        }
        while let Some(part) = r.word() {
            if r.word()? != "{" {
                return None;
            }
            match part.to_ascii_uppercase().as_str() {
                "WORDS" => {
                    while r.word()?.eq_ignore_ascii_case("word") {
                        let mut word = Word { text: r.word()?, start: r.number()?, end: r.number()?, phonemes: Vec::new() };
                        r.word()?;
                        loop {
                            let first = r.word()?;
                            if first == "}" {
                                break;
                            }
                            let phoneme = Phoneme { code: first.parse().ok()?, name: r.word()?, start: r.number()?, end: r.number()? };
                            r.rest_of_line();
                            word.phonemes.push(phoneme);
                        }
                        out.words.push(word);
                    }
                }
                "CLOSECAPTION" => loop {
                    let language = r.word()?;
                    if language == "}" {
                        break;
                    }
                    r.word()?;
                    while r.word()?.eq_ignore_ascii_case("phrase") {
                        out.captions.push(Caption { language: language.clone(), ..r.subtitle()? });
                    }
                },
                "OPTIONS" => loop {
                    match r.word()?.as_str() {
                        "}" => break,
                        "voice_duck" => out.duck = r.word()? != "0",
                        "speaker_name" => out.speaker = r.rest_of_line(),
                        _ => {}
                    }
                },
                other => {
                    let mut all: Vec<String> = Vec::new();
                    loop {
                        match r.word()? {
                            w if w == "}" => break,
                            w => all.push(w),
                        }
                    }
                    if other == "PLAINTEXT" {
                        out.text = all.join(" ");
                    }
                }
            }
        }
        out.text = out.text.trim_matches('"').trim().to_owned();
        Some(out)
    }

    pub fn write(&self) -> Vec<u8> {
        let short = |text: &str| -> String {
            // a brace of its own would end the part
            let clean: Vec<String> = text.split_whitespace().map(|w| w.replace(['{', '}', '"'], "")).filter(|w| !w.is_empty()).collect();
            clean.join(" ").chars().take(MOST).collect()
        };
        let plain = |text: &str| -> String {
            text.chars()
                .map(|c| match c {
                    '\u{2018}' | '\u{2019}' => '\'',
                    '\u{201c}' | '\u{201d}' => ' ',
                    c if u32::from(c) < 127 => c,
                    _ => '?',
                })
                .collect()
        };
        let mut out: Vec<u8> = format!("VERSION 1.2\r\nPLAINTEXT\r\n{{\r\n{}\r\n}}\r\nWORDS\r\n{{\r\n", short(&plain(&self.text))).into_bytes();
        for word in &self.words {
            let name: String = plain(&word.text).chars().filter(|c| !c.is_whitespace() && !matches!(c, '{' | '}')).take(60).collect();
            let name = if name.is_empty() { "-" } else { &name };
            out.extend(format!("WORD {name} {:.3} {:.3}\r\n{{\r\n", word.start, word.end).bytes());
            for p in &word.phonemes {
                out.extend(format!("{} {} {:.3} {:.3} 1.000 0\r\n", p.code, p.name, p.start, p.end).bytes());
            }
            out.extend(b"}\r\n");
        }
        out.extend(b"}\r\nEMPHASIS\r\n{\r\n}\r\nCLOSECAPTION\r\n{\r\n");
        let mut languages: Vec<&str> = Vec::new();
        for c in &self.captions {
            if !languages.contains(&c.language.as_str()) {
                languages.push(&c.language);
            }
        }
        for language in languages {
            out.extend(format!("{language}\r\n{{\r\n").bytes());
            for c in self.captions.iter().filter(|c| c.language == language) {
                let wide: Vec<u8> = format!("\"{}\"", short(&c.text)).encode_utf16().take(1020).flat_map(u16::to_le_bytes).collect();
                out.extend(format!("PHRASE unicode {} ", wide.len()).bytes());
                out.extend(wide);
                out.extend(format!(" {:.3} {:.3}\r\n", c.start, c.end).bytes());
            }
            out.extend(b"}\r\n");
        }
        let speaker: String = plain(&self.speaker).chars().filter(|c| !matches!(c, '{' | '}' | '\r' | '\n')).take(31).collect();
        out.extend(format!("}}\r\nOPTIONS\r\n{{\r\nvoice_duck {}\r\n", u8::from(self.duck)).bytes());
        if !speaker.trim().is_empty() {
            out.extend(format!("speaker_name {}\r\n", speaker.trim()).bytes());
        }
        out.extend(b"}\r\n");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read() {
        let phonemes = vec![Phoneme { code: 104, name: "hh".into(), start: 0.1, end: 0.15 }, Phoneme { code: 593, name: "ay".into(), start: 0.15, end: 0.4 }];
        let file = LipFile {
            text: "Hi, there.".into(),
            words: vec![Word { text: "Hi".into(), start: 0.1, end: 0.4, phonemes }, Word { text: "there".into(), start: 0.4, end: 0.8, phonemes: Vec::new() }],
            captions: vec![Caption { language: "english".into(), text: "Hi, thère \u{416}.".into(), start: 0.1, end: 0.8 }],
            duck: true,
            speaker: "Velvet Velour".into(),
        };
        assert_eq!(LipFile::parse(&file.write()).unwrap(), file);
        let odd = LipFile { text: "a } b { \"c\"".into(), captions: vec![Caption { text: "x".repeat(5000), language: "english".into(), ..Default::default() }], ..file };
        let odd = LipFile::parse(&odd.write()).unwrap();
        assert_eq!((odd.text.as_str(), odd.captions[0].text.len()), ("a b c", MOST));
        assert!(LipFile::parse(b"RIFF").is_none());
    }

    /// Every file of the game (`BCK_GAME`) is read, and read the same after writing.
    #[test]
    #[ignore = "needs the game"]
    fn the_games_files() {
        let mut folders = vec![std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap()).join("Unofficial_Patch/sound")];
        let (mut n, mut bad, mut words, mut silent) = (0, Vec::new(), 0, 0);
        while let Some(folder) = folders.pop() {
            for e in std::fs::read_dir(folder).unwrap().flatten() {
                let path = e.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lip")) {
                    n += 1;
                    let Some(file) = LipFile::parse(&std::fs::read(&path).unwrap()) else {
                        bad.push(path);
                        continue;
                    };
                    words += file.words.len();
                    silent += usize::from(file.captions.is_empty());
                    let again = LipFile::parse(&file.write()).unwrap();
                    let times = |f: &LipFile| f.words.iter().flat_map(|w| w.phonemes.iter().map(|p| (p.code, (p.start * 1000.0).round() as i32))).collect::<Vec<_>>();
                    assert_eq!((times(&file), again.words.len(), again.captions.len()), (times(&again), file.words.len(), file.captions.len()), "{path:?}");
                }
            }
        }
        println!("{n} files, {words} words, {silent} without a subtitle, {} not read: {bad:#?}", bad.len());
        assert!(bad.len() < 5); // three are broken for the game too
    }
}
