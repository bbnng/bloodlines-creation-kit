//! What a written line sounds like: from the CMU dictionary, a list of the game's own names, and
//! rules learnt from the dictionary for all other words.

use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

/// The sounds the recogniser knows, in its order.
pub const SOUNDS: [&str; 41] = [
    "sil", "aa", "ae", "ah", "ao", "aw", "ay", "b", "ch", "d", "dh", "eh", "er", "ey", "f", "g", "hh", "ih", "iy", "jh", "k", "l", "m", "n", "ng",
    "ow", "oy", "p", "r", "s", "sh", "t", "th", "uh", "uw", "v", "w", "y", "z", "zh", "ax",
];

/// A word of the line and the ways it may be said, each a list of places in `SOUNDS`.
#[derive(Debug, Clone, PartialEq)]
pub struct Spoken {
    pub text: String,
    pub ways: Vec<Vec<u8>>,
    /// It was found, and not only guessed from its letters.
    pub known: bool,
}

struct Lists {
    /// Lines of a word and its ways, sorted.
    words: String,
    starts: Vec<u32>,
    names: HashMap<String, Vec<Vec<u8>>>,
    rules: String,
}

fn number_of(sound: &str) -> u8 {
    SOUNDS.iter().position(|s| *s == sound).unwrap_or(0) as u8
}

fn unpacked(bytes: &[u8]) -> String {
    let mut out = String::new();
    // both files are part of the program
    let _ = flate2::read::GzDecoder::new(bytes).read_to_string(&mut out);
    out
}

fn lists() -> &'static Lists {
    static LISTS: OnceLock<Lists> = OnceLock::new();
    LISTS.get_or_init(|| {
        let words = unpacked(include_bytes!("../data/words.gz"));
        let starts = std::iter::once(0).chain(words.bytes().enumerate().filter(|b| b.1 == b'\n').map(|b| b.0 as u32 + 1)).collect();
        let mut names: HashMap<String, Vec<Vec<u8>>> = HashMap::new();
        for line in include_str!("../data/names.txt").lines() {
            let mut parts = line.split_whitespace();
            if let Some(name) = parts.next() {
                names.entry(name.to_owned()).or_default().push(parts.map(number_of).collect());
            }
        }
        Lists { words, starts, names, rules: unpacked(include_bytes!("../data/rules.gz")) }
    })
}

fn coded(way: &str) -> Vec<u8> {
    way.bytes().map(|b| b.saturating_sub(b'@').min(40)).collect()
}

fn listed(word: &str) -> Option<Vec<Vec<u8>>> {
    let l = lists();
    if let Some(ways) = l.names.get(word) {
        return Some(ways.clone());
    }
    let line = |i: usize| l.words[l.starts[i] as usize..].lines().next().unwrap_or("");
    let head = |i: usize| line(i).split(' ').next().unwrap_or("");
    let (mut low, mut high) = (0, l.starts.len() - 1);
    while low < high {
        let middle = (low + high) / 2;
        if head(middle) < word { low = middle + 1 } else { high = middle }
    }
    (low < l.starts.len() - 1 && head(low) == word).then(|| line(low).split(' ').skip(1).map(coded).collect())
}

/// By its letters: the rule that sees the most of what is around a letter counts.
fn guessed(word: &str) -> Vec<u8> {
    static RULES: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let rules = RULES.get_or_init(|| lists().rules.lines().filter_map(|l| l.split_once(' ')).collect());
    let framed = format!("____{word}_____");
    let mut out = Vec::new();
    for i in 4..4 + word.len() {
        for (left, right) in [(3, 4), (3, 3), (2, 3), (2, 2), (1, 2), (1, 1), (0, 1), (0, 0)] {
            let key = format!("{}|{}", &framed[i - left..i], &framed[i..=i + right]);
            if let Some(sounds) = rules.get(key.as_str()) {
                out.extend(coded(sounds));
                break;
            }
        }
    }
    out
}

/// The ways a word in small letters may be said, and whether it is a known one.
fn ways_of(word: &str) -> (Vec<Vec<u8>>, bool) {
    if let Some(ways) = listed(word) {
        return (ways, true);
    }
    // "dont", "im"
    for (at, _) in word.char_indices().skip(1) {
        let with = format!("{}'{}", &word[..at], &word[at..]);
        if matches!(&word[at..], "t" | "s" | "d" | "m" | "ll" | "ve" | "re")
            && let Some(ways) = listed(&with)
        {
            return (ways, true);
        }
    }
    let end = |ways: Vec<Vec<u8>>, end: &[&str]| -> Vec<Vec<u8>> { ways.into_iter().map(|w| w.into_iter().chain(end.iter().map(|e| number_of(e))).collect()).collect() };
    if let Some(base) = word.strip_suffix("'s").or_else(|| word.strip_suffix("s'")).or_else(|| word.strip_suffix('s'))
        && base.len() > 1
        && let Some(ways) = listed(base)
    {
        let last = ways.first().and_then(|w| w.last()).map_or("", |s| SOUNDS[usize::from(*s)]);
        let sound: &[&str] = match last {
            "s" | "z" | "sh" | "zh" | "ch" | "jh" => &["ax", "z"],
            "p" | "t" | "k" | "f" | "th" => &["s"],
            _ => &["z"],
        };
        return (end(ways, sound), true);
    }
    // "runnin'"
    if let Some(ways) = word.strip_suffix("in'").or_else(|| word.strip_suffix("in")).and_then(|base| listed(&format!("{base}ing"))) {
        return (ways.into_iter().map(|mut w| { w.pop(); w.push(number_of("n")); w }).collect(), true);
    }
    // "nooooo", "yessss"
    for most in [2, 1] {
        let mut short = String::new();
        for c in word.chars() {
            if !short.chars().rev().take(most).all(|s| s == c) || short.chars().count() < most {
                short.push(c);
            }
        }
        if short != word
            && let Some(ways) = listed(&short)
        {
            return (ways, true);
        }
    }
    let plain: String = word.chars().filter(|c| *c != '\'').collect();
    if plain != word
        && let Some(ways) = listed(&plain)
    {
        return (ways, true);
    }
    // two words in one
    for at in 3..plain.len().saturating_sub(2) {
        if let (Some(a), Some(b)) = (listed(&plain[..at]), listed(&plain[at..])) {
            return (vec![a[0].iter().chain(&b[0]).copied().collect()], true);
        }
    }
    let guess = guessed(&plain);
    (if guess.is_empty() { Vec::new() } else { vec![guess] }, false)
}

fn in_words(n: u64) -> String {
    const SMALL: [&str; 20] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen",
        "sixteen", "seventeen", "eighteen", "nineteen",
    ];
    const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let and = |head: String, rest: u64| if rest == 0 { head } else { format!("{head} {}", in_words(rest)) };
    match n {
        0..20 => SMALL[n as usize].to_owned(),
        20..100 => and(TENS[(n / 10) as usize].to_owned(), n % 10),
        100..1000 => and(format!("{} hundred", in_words(n / 100)), n % 100),
        1000..1_000_000 => and(format!("{} thousand", in_words(n / 1000)), n % 1000),
        1_000_000..1_000_000_000 => and(format!("{} million", in_words(n / 1_000_000)), n % 1_000_000),
        _ => n.to_string().bytes().map(|d| SMALL[usize::from(d - b'0')]).collect::<Vec<_>>().join(" "),
    }
}

/// A number as it is said: `1995` as a year, `2nd` as an order.
fn number_said(digits: &str, after: &str) -> String {
    let Ok(n) = digits.parse::<u64>() else { return String::new() };
    if digits.len() > 1 && digits.starts_with('0') {
        return digits.bytes().map(|d| in_words(u64::from(d - b'0'))).collect::<Vec<_>>().join(" ");
    }
    let said = match n {
        1100..2000 if n % 100 == 0 => format!("{} hundred", in_words(n / 100)),
        1100..2000 | 2010..2100 if n % 100 < 10 => format!("{} oh {}", in_words(n / 100), in_words(n % 100)),
        1100..2000 | 2010..2100 => format!("{} {}", in_words(n / 100), in_words(n % 100)),
        _ => in_words(n),
    };
    if !matches!(after, "st" | "nd" | "rd" | "th") {
        return said;
    }
    let (head, last) = said.rsplit_once(' ').map_or(("", said.as_str()), |(h, l)| (h, l));
    let order = match last {
        "one" => "first".into(),
        "two" => "second".into(),
        "three" => "third".into(),
        "five" => "fifth".into(),
        "eight" => "eighth".into(),
        "nine" => "ninth".into(),
        "twelve" => "twelfth".into(),
        l if l.ends_with('y') => format!("{}ieth", &l[..l.len() - 1]),
        l => format!("{l}th"),
    };
    format!("{head} {order}")
}

/// The line without the notes in [brackets] that the game does not show either.
pub fn without_notes(text: &str) -> String {
    let mut depth = 0;
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words of a line, in the order they are said.
pub fn spoken(text: &str) -> Vec<Spoken> {
    let text: String = without_notes(text)
        .chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '`' | '\u{b4}' => '\'',
            c => c,
        })
        .collect();
    let mut out: Vec<Spoken> = Vec::new();
    let mut add = |shown: &str, said: &str| {
        let ways: Vec<(Vec<Vec<u8>>, bool)> = said.split_whitespace().map(ways_of).filter(|w| !w.0.is_empty()).collect();
        let known = ways.iter().all(|w| w.1);
        let ways = match ways.len() {
            0 => return,
            1 => ways.into_iter().next().unwrap_or_default().0,
            _ => vec![ways.into_iter().flat_map(|w| w.0.into_iter().next().unwrap_or_default()).collect()],
        };
        out.push(Spoken { text: shown.to_owned(), ways, known });
    };
    for whole in text.split(|c: char| c.is_whitespace() || matches!(c, '-' | '\u{2013}' | '\u{2014}' | '/' | '_' | '~' | '\u{2026}')) {
        let bare = whole.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '$' | '%' | '&' | '#'));
        // "L.A.", "F.B.I"
        let parts: Vec<&str> = bare.split('.').filter(|p| !p.is_empty()).collect();
        if parts.len() > 1 && parts.iter().all(|p| p.chars().count() == 1 && p.chars().all(char::is_alphabetic)) {
            add(bare, &parts.join(" ").to_lowercase());
            continue;
        }
        for piece in bare.split(|c: char| matches!(c, '.' | '?' | '!' | ';' | ':' | '"' | '*' | '(' | ')')).filter(|p| !p.is_empty()) {
            let small = piece.to_lowercase();
            let digits: String = small.chars().filter(char::is_ascii_digit).collect();
            if !digits.is_empty() {
                let after: String = small.chars().skip_while(|c| !c.is_ascii_digit()).filter(|c| c.is_ascii_alphabetic()).collect();
                let before: String = small.chars().take_while(|c| !c.is_ascii_digit()).filter(|c| c.is_ascii_alphabetic()).collect();
                let mut said = format!("{before} {}", number_said(&digits, &after));
                if !matches!(after.as_str(), "" | "st" | "nd" | "rd" | "th") {
                    said += &format!(" {after}");
                }
                said += if small.contains('$') { " dollars" } else if small.contains('%') { " percent" } else { "" };
                add(piece, &said);
                continue;
            }
            let word: String = small.chars().filter(|c| c.is_ascii_alphabetic() || *c == '\'').collect::<String>().trim_start_matches('\'').to_owned();
            let word = match word.as_str() {
                "mr" => "mister",
                "mrs" => "missus",
                "ms" => "miz",
                "dr" => "doctor",
                "vs" => "versus",
                "etc" => "et cetera",
                "ok" => "okay",
                "" if small.contains('&') => "and",
                w => w.trim_end_matches('\''),
            }
            .to_owned();
            // "CDC" is read letter by letter
            let shouted = piece.len() > 1 && piece.len() < 5 && piece.chars().all(|c| c.is_ascii_uppercase());
            if shouted && (listed(&word).is_none() && !word.contains(['a', 'e', 'i', 'o', 'u'])) {
                add(piece, &word.chars().map(String::from).collect::<Vec<_>>().join(" "));
            } else {
                add(piece, &word);
            }
        }
    }
    out
}

/// Whether the rules of English say nothing about this line: another alphabet, or hardly a known word.
pub fn is_foreign(text: &str) -> bool {
    let text = without_notes(text);
    let all = text.chars().filter(|c| c.is_alphabetic()).count();
    let latin = text.chars().filter(char::is_ascii_alphabetic).count();
    let words = spoken(&text);
    let known = words.iter().filter(|w| w.known).count();
    all > 0 && (latin * 10 < all * 8 || (words.len() > 3 && known * 10 < words.len() * 6))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> String {
        let one = |w: &Spoken| w.ways[0].iter().map(|s| SOUNDS[usize::from(*s)]).collect::<Vec<_>>().join(" ");
        spoken(text).iter().map(one).collect::<Vec<_>>().join(" | ")
    }

    #[test]
    fn lines_as_they_are_said() {
        assert_eq!(said("[angry]You're  late."), "y uh r | l ey t");
        assert_eq!(said("Dont!"), said("don't"));
        assert_eq!(said("The Tremere's"), "dh ax | t r ax m ih r z");
        assert_eq!(said("runnin'"), "r ah n ih n");
        assert_eq!(said("Nooooo"), said("no"));
        assert_eq!(said("$25"), said("twentyfive dollars").replace(" | ", " "));
        assert_eq!(said("1994"), said("nineteen ninetyfour").replace(" | ", " "));
        assert_eq!(said("L.A. CDC"), "eh l ey | s iy d iy s iy".replace("eh l ey", &said("l a").replace(" | ", " ")));
        assert_eq!(spoken("Well... I --\"think\" so").len(), 4);
        assert_eq!(spoken(" ... [sighs]").len(), 0);
        let odd = spoken("zorbulan");
        assert!(!odd[0].known && odd[0].ways[0].len() > 5, "{odd:?}");
        assert!(is_foreign("Привет, как дела?") && is_foreign("Ich weiß nicht, wovon du sprichst, Kleiner"));
        assert!(!is_foreign("I don't know what you're talking about, kiddo."));
    }
}
