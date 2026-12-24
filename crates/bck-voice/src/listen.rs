//! When each word and each sound of it is spoken.
//!
//! With the written line, the words are laid over the recording as they fit best. Without one, or if
//! it does not fit (another language), only the sounds themselves are heard.

use crate::audio::Sound;
use crate::hear::{PER_SECOND, bands};
use crate::net::{follows, likely, usual};
use crate::words::{SOUNDS, is_foreign, spoken};

const COUNT: usize = SOUNDS.len();

/// A sound of the language (a place in `SOUNDS`) and its time in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Said {
    pub sound: u8,
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// Empty if nobody wrote down what is said here.
    pub text: String,
    pub said: Vec<Said>,
}

impl Word {
    pub fn start(&self) -> f32 {
        self.said.first().map_or(0.0, |s| s.start)
    }
    pub fn end(&self) -> f32 {
        self.said.last().map_or(0.0, |s| s.end)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Heard {
    pub words: Vec<Word>,
    /// The words are those of the written line.
    pub by_text: bool,
    /// How well the line fits: 0 is as good as anything else could, less is worse.
    pub fit: f32,
    pub seconds: f32,
}

/// How much the commonness of a sound is taken out of what the network says.
const EVEN: f32 = 0.3;
/// A line that fits worse is another one, or in another language.
pub const WORST_FIT: f32 = -1.25;
/// What it costs to hear something that is not written, for each look.
const UNWRITTEN: f32 = 1.5;
/// Looks a pause and a sound have at least.
const PAUSE: usize = 5;
const SHORTEST: usize = 2;

type Scores = Vec<[f32; COUNT]>;

/// A step on the way through the line.
struct State {
    /// `None`: anything at all.
    sound: Option<u8>,
    /// Which sound of the line it is part of.
    part: u32,
    stays: bool,
    from: Vec<u32>,
    cost: f32,
}

struct Way {
    states: Vec<State>,
    ends: Vec<u32>,
    /// Word, sound; no word for a pause.
    parts: Vec<(Option<usize>, Option<u8>)>,
}

impl Way {
    /// Goes on from `ends` through one sound, and says where that ends.
    fn add(&mut self, ends: Vec<u32>, word: Option<usize>, sound: Option<u8>, least: usize, cost: f32) -> u32 {
        let part = self.parts.len() as u32;
        self.parts.push((word, sound));
        let mut from = ends;
        for i in 0..least {
            self.states.push(State { sound, part, stays: i + 1 == least, from, cost: if i == 0 { cost } else { 0.0 } });
            from = vec![self.states.len() as u32 - 1];
        }
        from[0]
    }

    /// A pause or something unwritten may come here.
    fn may_pause(&mut self) {
        let before = self.ends.clone();
        let pause = self.add(before.clone(), None, Some(0), PAUSE, 1.0);
        let other = self.add(before, None, None, PAUSE * 2, 3.0);
        let after = self.add(vec![other], None, Some(0), PAUSE, 1.0);
        self.ends.extend([pause, other, after]);
    }
}

/// `START` among the states a state may come from: the line may begin there.
const START: u32 = u32::MAX;

fn along(scores: &Scores, way: &Way) -> Option<Vec<u32>> {
    const NEVER: f32 = -1e9;
    let n = way.states.len();
    let mut before = vec![NEVER; n];
    let mut now = vec![NEVER; n];
    // 0: it stayed; otherwise which of `from` it came from, plus one
    let mut came: Vec<u8> = vec![0; n * scores.len()];
    for (t, row) in scores.iter().enumerate() {
        let best = row.iter().copied().fold(f32::MIN, f32::max);
        for (i, s) in way.states.iter().enumerate() {
            let (mut value, mut by) = (if s.stays { before[i] } else { NEVER }, 0);
            for (k, f) in s.from.iter().enumerate().take(254) {
                let v = if *f == START { if t == 0 { 0.0 } else { NEVER } } else { before[*f as usize] } - s.cost;
                if v > value {
                    (value, by) = (v, k as u8 + 1);
                }
            }
            now[i] = (value + s.sound.map_or(best - UNWRITTEN, |s| row[usize::from(s)])).max(NEVER);
            came[t * n + i] = by;
        }
        std::mem::swap(&mut before, &mut now);
    }
    let mut at = *way.ends.iter().filter(|e| **e != START).max_by(|a, b| before[**a as usize].total_cmp(&before[**b as usize]))?;
    if before[at as usize] <= NEVER / 2.0 {
        return None;
    }
    let mut path = vec![0; scores.len()];
    for t in (0..scores.len()).rev() {
        path[t] = at;
        let by = came[t * n + at as usize];
        if by > 0 && t > 0 {
            at = way.states[at as usize].from[usize::from(by) - 1];
        }
    }
    Some(path)
}

/// The most likely sounds from look `first` to `last`, without a line.
fn freely(scores: &Scores, first: usize, last: usize) -> Vec<(u8, usize, usize)> {
    const NEVER: f32 = -1e9;
    let follows = follows();
    let least = |s: usize| if s == 0 { PAUSE } else { 3 };
    let looks = last - first;
    // the sum of a sound's scores up to each look
    let mut sums = vec![[0.0f32; COUNT]; looks + 1];
    for t in 0..looks {
        for s in 0..COUNT {
            sums[t + 1][s] = sums[t][s] + scores[first + t][s];
        }
    }
    // the best way that lets a sound begin here, and the sound before it
    let mut begins = vec![[(NEVER, 0u8); COUNT]; looks + 1];
    begins[0] = [(0.0, 0); COUNT];
    // for a sound that ends here: where it began
    let mut began = vec![[0u32; COUNT]; looks + 1];
    let mut open = [(NEVER, 0u32); COUNT];
    let mut done = [NEVER; COUNT];
    for t in 1..=looks {
        for s in 0..COUNT {
            if let Some(b) = t.checked_sub(least(s)) {
                let value = begins[b][s].0 - sums[b][s];
                if value > open[s].0 {
                    open[s] = (value, b as u32);
                }
            }
            done[s] = open[s].0 + sums[t][s];
            began[t][s] = open[s].1;
        }
        for s in 0..COUNT {
            for p in (0..COUNT).filter(|p| *p != s) {
                let value = done[p] + follows[p * COUNT + s] * 0.6 - 0.8;
                if value > begins[t][s].0 {
                    begins[t][s] = (value, p as u8);
                }
            }
        }
    }
    let mut out = Vec::new();
    let (mut s, mut end) = ((0..COUNT).max_by(|a, b| done[*a].total_cmp(&done[*b])).unwrap_or(0), looks);
    while end > 0 {
        let begin = began[end][s] as usize;
        out.push((s as u8, first + begin, first + end));
        s = usize::from(begins[begin][s].1);
        end = begin;
    }
    out.reverse();
    out
}

/// Sounds without a line, as one word from pause to pause.
fn unwritten(scores: &Scores, first: usize, last: usize) -> Vec<Word> {
    let mut words = vec![Word { text: String::new(), said: Vec::new() }];
    for (sound, a, b) in freely(scores, first, last) {
        match words.last_mut() {
            Some(w) if sound != 0 => w.said.push(Said { sound, start: a as f32 / PER_SECOND, end: b as f32 / PER_SECOND }),
            _ => words.push(Word { text: String::new(), said: Vec::new() }),
        }
    }
    words.retain(|w| !w.said.is_empty());
    words
}

/// Listens to a recording. `text` is the written line, if there is one.
pub fn listen(sound: &Sound, text: Option<&str>) -> Heard {
    let usual = usual();
    let mut scores = likely(&bands(sound));
    for row in &mut scores {
        row.iter_mut().zip(usual).for_each(|(v, u)| *v -= EVEN * u);
    }
    let mut heard = Heard { seconds: sound.seconds(), ..Heard::default() };
    if scores.len() < PAUSE * 2 {
        return heard;
    }
    if let Some(text) = text.filter(|t| !is_foreign(t)) {
        if let Some((words, fit)) = by_text(&scores, text) {
            heard.fit = fit;
            if fit > WORST_FIT {
                heard.words = words;
                heard.by_text = true;
                return heard;
            }
        }
    }
    heard.words = unwritten(&scores, 0, scores.len());
    heard
}

fn by_text(scores: &Scores, text: &str) -> Option<(Vec<Word>, f32)> {
    let line = spoken(text);
    if line.is_empty() {
        return None;
    }
    let mut way = Way { states: Vec::new(), ends: vec![START], parts: Vec::new() };
    way.may_pause();
    for (w, word) in line.iter().enumerate() {
        let before = way.ends.clone();
        way.ends = word
            .ways
            .iter()
            .filter(|sounds| !sounds.is_empty())
            .map(|sounds| {
                let last = sounds.iter().fold(before.clone(), |ends, s| vec![way.add(ends, Some(w), Some(*s), SHORTEST, 0.0)]);
                last[0]
            })
            .collect();
        way.may_pause();
    }
    let path = along(scores, &way)?;
    let mut words: Vec<Word> = Vec::new();
    let (mut fit, mut looks) = (0.0, 0);
    let mut t = 0;
    let mut last_word = None;
    while t < path.len() {
        let part = way.states[path[t] as usize].part;
        let end = t + path[t..].iter().take_while(|s| way.states[**s as usize].part == part).count();
        match way.parts[part as usize] {
            (Some(w), Some(sound)) => {
                if last_word != Some(w) {
                    words.push(Word { text: line[w].text.clone(), said: Vec::new() });
                    last_word = Some(w);
                }
                for row in &scores[t..end] {
                    fit += row[usize::from(sound)] - row.iter().copied().fold(f32::MIN, f32::max);
                }
                looks += end - t;
                if let Some(word) = words.last_mut() {
                    word.said.push(Said { sound, start: t as f32 / PER_SECOND, end: end as f32 / PER_SECOND });
                }
            }
            (_, None) => {
                fit -= UNWRITTEN * (end - t) as f32;
                looks += end - t;
                words.extend(unwritten(scores, t, end));
            }
            _ => {}
        }
        t = end;
    }
    Some((words, fit / looks.max(1) as f32))
}
