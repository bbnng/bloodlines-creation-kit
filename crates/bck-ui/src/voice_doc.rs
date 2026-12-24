//! Voices and lip sync: every recording of a character, what is said in it and how the mouth moves
//! to it; and bringing in recordings of one's own.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bck_formats::lip::LipFile;
use bck_project::voices::{self, VoiceReport, is_own, is_sound, words_of};
use bck_vfs::VirtualFs;
use bck_voice::audio::{ENDINGS, Sound};
use rune::{El, FileDialogOptions, GrowthSpec, LineCap, Shape, TextEdit, Tx, canvas, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextArea, glyphs};

use crate::EditorState;
use crate::docs::Doc;
use crate::state::Tone;
use crate::theme::{self, PAD, count, heading, hint, icon_button, line, list_row, muted, plural};

pub const TITLE: &str = "Voices";
/// Seconds of a recording beside each other.
const ROW_SECONDS: f32 = 4.0;
/// Looks at the loudness for each of them.
const PEAKS: usize = 60;
/// Longer sounds are music, not speech.
const LONGEST: f32 = 240.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Only {
    #[default]
    Mine,
    NoLips,
    All,
}

struct Row {
    sound: String,
    lips: bool,
    own: bool,
}

/// The recording that is shown.
struct Shown {
    sound: String,
    seconds: f32,
    peaks: Vec<f32>,
    lips: Option<LipFile>,
    own: bool,
}

#[derive(Default)]
pub struct VoicesDoc {
    query: TextEdit,
    only: Only,
    rows: Vec<Row>,
    hits: Vec<usize>,
    shown: Option<Shown>,
    words: TextEdit,
    /// How wide the rows of the recording are.
    wide: f32,
    /// Which files of the game the list was made from.
    of: usize,
    folder: String,
}

fn without_ending(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |p| p.0)
}

/// Like `mercurio, line 11`, and where that is.
fn name_of(sound: &str) -> (String, String) {
    let place = without_ending(sound).trim_start_matches("sound/").trim_start_matches("character/");
    let (folder, file) = place.rsplit_once('/').unwrap_or(("", place));
    let line = || {
        let (line, column) = file.strip_prefix("line")?.split_once("_col_")?;
        let (above, who) = folder.rsplit_once('/').unwrap_or(("", folder));
        let more = match column.get(..1)? {
            "f" => " (to a woman)",
            "n" => " (to a Malkavian)",
            _ => "",
        };
        Some((format!("{who}, line {line}{more}"), above.trim_start_matches("dlg/").to_owned()))
    };
    line().unwrap_or_else(|| (file.replace('_', " "), folder.to_owned()))
}

impl Shown {
    fn read(vfs: &VirtualFs, mod_folder: &str, sound: &str) -> Result<Self, String> {
        let bytes = vfs.read(sound).map_err(|e| e.to_string())?;
        let read = Sound::read(bytes, sound.rsplit('.').next().unwrap_or_default())?;
        let step = (read.rate as f32 / PEAKS as f32).max(1.0) as usize;
        let mut peaks: Vec<f32> = read.samples.chunks(step).map(|c| c.iter().fold(0.0f32, |m, s| m.max(s.abs()))).collect();
        let most = peaks.iter().copied().fold(0.05, f32::max);
        peaks.iter_mut().for_each(|p| *p /= most);
        let place = without_ending(sound);
        let lips = vfs.read(&format!("{place}.lip")).ok().and_then(|b| LipFile::parse(&b));
        Ok(Self { sound: sound.to_owned(), seconds: read.seconds(), peaks, lips, own: is_own(vfs, mod_folder, place.trim_end_matches("_own")) })
    }

    /// The sound of the language at a time.
    fn at(&self, time: f32) -> Option<&str> {
        let all = self.lips.iter().flat_map(|l| &l.words).flat_map(|w| &w.phonemes);
        all.filter(|p| p.start <= time && time < p.end).map(|p| p.name.as_str()).last()
    }
}

impl VoicesDoc {
    fn fill(&mut self, s: &VirtualFs, folder: &str) {
        self.of = std::ptr::from_ref(s) as usize;
        folder.clone_into(&mut self.folder);
        let mods = s.mounted_root.as_deref().filter(|_| !folder.is_empty()).map(|root| bck_vfs::mod_dir(root, folder));
        self.rows = s
            .entries()
            .filter(|e| is_sound(&e.path))
            .filter_map(|e| {
                let lips = s.get(&format!("{}.lip", without_ending(&e.path)));
                let own = mods.as_ref().is_some_and(|m| [Some(e), lips].iter().flatten().any(|e| e.source.disk_path().starts_with(m)));
                let speaks = lips.is_some() || e.path.to_ascii_lowercase().starts_with("sound/character/");
                speaks.then(|| Row { sound: e.path.clone(), lips: lips.is_some(), own })
            })
            .collect();
        let number = |p: &str| p.rsplit_once("/line").and_then(|(_, n)| n.split('_').next()?.parse::<u32>().ok());
        self.rows.sort_by(|a, b| {
            let folder = |r: &Row| r.sound.rsplit_once('/').map(|f| f.0.to_owned());
            folder(a).cmp(&folder(b)).then(number(&a.sound).cmp(&number(&b.sound))).then_with(|| a.sound.cmp(&b.sound))
        });
        self.narrow();
    }

    fn narrow(&mut self) {
        let words: Vec<String> = self.query.text.to_lowercase().split_whitespace().map(str::to_owned).collect();
        let fits = |r: &Row| {
            let kind = match self.only {
                Only::Mine => r.own,
                Only::NoLips => !r.lips && r.sound.to_ascii_lowercase().contains("/character/"),
                Only::All => true,
            };
            kind && {
                let (name, folder) = name_of(&r.sound);
                let all = format!("{name} {folder} {}", r.sound).to_lowercase();
                words.iter().all(|w| all.contains(w.as_str()))
            }
        };
        self.hits = (0..self.rows.len()).filter(|i| fits(&self.rows[*i])).collect();
    }
}

fn front(s: &mut EditorState) -> Option<&mut VoicesDoc> {
    match s.front_doc_mut()? {
        Doc::Voices(d) => Some(d),
        _ => None,
    }
}

/// Whether a file of the user is a recording.
pub fn is_recording(file: &Path) -> bool {
    file.extension().is_some_and(|e| ENDINGS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Lets the user choose a recording for a place (without an ending) in the game.
pub fn choose_recording(tx: &mut Tx, place: String, words: Option<String>) {
    let kinds = ENDINGS.map(str::to_owned).to_vec();
    let options = FileDialogOptions { title: "Choose a recording".into(), filters: vec![("Recordings (WAV, MP3, OGG, FLAC, M4A)".into(), kinds)], ..Default::default() };
    tx.open_file(options, move |s: &mut EditorState, answer, _| match answer {
        Ok(Some(file)) => s.bring_voice(place, file, words),
        Ok(None) => {}
        Err(e) => s.tell(Tone::Bad, "The file window did not open", e.to_string()),
    });
}

impl EditorState {
    /// Opens the window, with a recording if one is meant.
    pub fn open_voices(&mut self, sound: Option<&str>) {
        self.commit_property();
        let at = self.docs.iter().position(|d| matches!(d, Doc::Voices(_))).unwrap_or_else(|| {
            self.docs.push(Doc::Voices(Box::default()));
            self.docs.len() - 1
        });
        self.front = Some(at);
        self.refresh_voices();
        if let Some(Doc::Voices(d)) = self.docs.get_mut(at) {
            let hidden = |s: &str| !d.hits.iter().any(|i| d.rows[*i].sound.eq_ignore_ascii_case(s));
            if sound.map_or(d.only == Only::Mine && d.hits.is_empty(), hidden) {
                d.query = TextEdit::default();
                d.only = Only::All;
                d.narrow();
            }
        }
        if let Some(sound) = sound {
            self.show_voice(sound);
        }
    }

    pub fn show_voice(&mut self, sound: &str) {
        let vfs = self.vfs.clone();
        let read = Shown::read(&vfs, &self.settings.mod_folder, sound);
        let words = words_of(&vfs, sound).unwrap_or_default();
        let Some(d) = front(self) else { return };
        d.words = TextEdit::new(words);
        match read {
            Ok(shown) => d.shown = Some(shown),
            Err(e) => self.tell(Tone::Bad, "This sound cannot be shown", format!("{sound}\n{e}")),
        }
    }

    /// The list follows the game's files.
    pub fn refresh_voices(&mut self) -> bool {
        let (vfs, folder) = (self.vfs.clone(), self.settings.mod_folder.clone());
        let Some(d) = self.docs.iter_mut().find_map(|d| if let Doc::Voices(d) = d { Some(d) } else { None }) else { return false };
        if d.of == Arc::as_ptr(&vfs) as usize && d.folder == folder {
            return false;
        }
        d.fill(&vfs, &folder);
        if let Some(sound) = d.shown.as_ref().map(|s| s.sound.clone()) {
            // a new recording can have another ending
            let place = without_ending(&sound).trim_end_matches("_own").to_owned();
            let now = voices::voice_at(&vfs, &place).map_or(sound, |v| v.sound);
            d.shown = Shown::read(&vfs, &folder, &now).ok();
        }
        true
    }

    fn has_mod(&mut self) -> bool {
        let chosen = !self.settings.mod_folder.trim().is_empty();
        if !chosen {
            self.tell(Tone::Info, "Choose a mod first", "File > Choose mod: the recording goes into its folder.");
        }
        chosen
    }

    /// Brings a recording into the mod, with lips that move to it.
    pub fn bring_voice(&mut self, place: String, file: PathBuf, words: Option<String>) {
        if !self.has_mod() {
            return;
        }
        crate::sound::stop(self); // the old file may be playing, and could not be replaced
        let (vfs, folder) = (self.vfs.clone(), self.settings.mod_folder.clone());
        self.call_in_background("Listening to the recording", move || {
            let done = voices::add_voice(&vfs, &folder, &place, &file, words.as_deref());
            Box::new(move |s: &mut Self| s.voices_done(vec![done]))
        });
    }

    /// Makes the lips move to sounds the game has. Without words, those of the line are taken.
    pub fn make_lips(&mut self, sounds: Vec<(String, Option<String>)>) {
        if !self.has_mod() || sounds.is_empty() {
            return;
        }
        let (vfs, folder) = (self.vfs.clone(), self.settings.mod_folder.clone());
        let what = if sounds.len() == 1 { "Listening to the recording".to_owned() } else { format!("Listening to {}", plural(sounds.len(), "recording")) };
        self.call_in_background(what, move || {
            let one = |(sound, words): (String, Option<String>)| {
                let words = words.or_else(|| words_of(&vfs, &sound));
                voices::make_lips(&vfs, &folder, &sound, words.as_deref())
            };
            let done = sounds.into_iter().map(one).collect();
            Box::new(move |s: &mut Self| s.voices_done(done))
        });
    }

    pub fn take_voice_away(&mut self, place: &str) {
        crate::sound::stop(self);
        match voices::remove_voice(&self.vfs, &self.settings.mod_folder, place) {
            Ok(()) => self.remount(),
            Err(e) => self.tell(Tone::Bad, "The recording is still there", e),
        }
    }

    fn voices_done(&mut self, done: Vec<Result<VoiceReport, String>>) {
        let good: Vec<&VoiceReport> = done.iter().filter_map(|d| d.as_ref().ok()).collect();
        let mut notes: Vec<String> = Vec::new();
        for note in done.iter().flat_map(|d| match d {
            Ok(r) => r.notes.clone(),
            Err(e) => vec![e.clone()],
        }) {
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        let more = notes.len().saturating_sub(4);
        notes.truncate(4);
        if more > 0 {
            notes.push(format!("And {more} more."));
        }
        self.made_voices = done.iter().map(|d| d.clone().map_err(|e| e.clone())).collect();
        let tone = if good.is_empty() { Tone::Bad } else if notes.is_empty() { Tone::Good } else { Tone::Info };
        let title = match &good[..] {
            [] => "The lips were not made".to_owned(),
            [one] => format!("The lips move to {}", name_of(&one.sound).0),
            many => format!("The lips move to {}", plural(many.len(), "recording")),
        };
        self.tell(tone, title, notes.join("\n"));
        if !good.is_empty() {
            self.remount();
        }
    }
}

// --------------------------------------------------------------------------------- the view

pub fn view(doc: &VoicesDoc, s: &EditorState, k: &'static Kit, _: &mut Vec<El>) -> El {
    let search = theme::search(&doc.query, "Search voices")
        .on_edit_opt(|s: &mut EditorState| front(s).map(|d| &mut d.query))
        .on_change(|s: &mut EditorState, _| {
            if let Some(d) = front(s) {
                d.narrow();
            }
        })
        .build(k)
        .key("voice-search");
    let chip = |label: &str, only: Only| {
        theme::chip(k, label, doc.only == only, move |s, _| {
            if let Some(d) = front(s) {
                d.only = only;
                d.narrow();
            }
        })
    };
    let missing: Vec<String> = doc.rows.iter().filter(|r| r.own && !r.lips).map(|r| r.sound.clone()).collect();
    let all_at_once = (missing.len() > 1).then(|| {
        Button::new(format!("Lip sync for {}", plural(missing.len(), "voice")))
            .control_size(ControlSize::Small)
            .help("For all recordings of your mod that have none")
            .on_press(move |s: &mut EditorState, _: &mut Tx| s.make_lips(missing.iter().map(|m| (m.clone(), None)).collect()))
            .build(k)
            .key("voice-all")
    });
    let top = row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .gap(2.0)
        .center_y()
        .child(el().w(260.0).shrink().min_w(120.0).child(search).pr(8.0))
        .child(chip("My mod", Only::Mine).help("What the chosen mod brings"))
        .child(chip("Without lip sync", Only::NoLips))
        .child(chip("All", Only::All))
        .child(el().grow(1.0))
        .child(muted(k, count(doc.hits.len())).color(k.c.text_faint))
        .children(all_at_once.map(|b| el().pl(8.0).child(b)));
    let list = if doc.hits.is_empty() {
        let (title, body) = match doc.only {
            Only::Mine => ("Your mod has no voices yet", "Choose a line in a conversation and press Add voice, or pick a recording of the game under All and replace it."),
            _ => ("Nothing found", "No voice has these words in its name."),
        };
        theme::empty(k, title, body)
    } else {
        let chosen = doc.shown.as_ref().and_then(|s| doc.hits.iter().position(|i| doc.rows[*i].sound == s.sound)).map(|i| format!("voice-{i}"));
        let rows = col().key("voice-rows").w_full().px(8.0).py(8.0).growth(GrowthSpec::default()).virtual_selected_row(chosen.as_deref()).reveal_selected(true).virtual_rows(
            doc.hits.len(),
            38.0,
            |_: &EditorState, i| Cow::Owned(format!("voice-{i}")),
            move |s: &EditorState, i| {
                let Some(Doc::Voices(d)) = s.front_doc() else { return el() };
                d.hits.get(i).map_or_else(el, |r| voice_row(d, &d.rows[*r], k))
            },
        );
        theme::scrolling(k, "voice-list", rows)
    };
    let side = match &doc.shown {
        Some(shown) => shown_view(doc, shown, s, k),
        None => theme::empty(k, "Pick a voice", "Here you see what is said and how the mouth moves to it."),
    };
    let body = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(col().w(300.0).h_full().child(list))
        .child(el().w(1.0).h_full().fill(k.c.border_weak))
        .child(col().grow(1.0).flex_basis(0.0).min_w(0.0).h_full().child(side));
    col().key("voices").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body)
}

fn voice_row(doc: &VoicesDoc, r: &Row, k: &Kit) -> El {
    let (name, folder) = name_of(&r.sound);
    let sound = r.sound.clone();
    let chosen = doc.shown.as_ref().is_some_and(|s| s.sound == r.sound);
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(name).font(k.ty.ui_compact).color(k.c.text_base).truncate())
        .child(muted(k, folder).color(k.c.text_faint).truncate());
    let mark = (!r.lips).then(|| theme::glyph(&glyphs::WARNING, 13.0, k.c.warning.fg).help("No lip sync: the mouth stays closed"));
    list_row(k, chosen).h(38.0).on_press(move |s: &mut EditorState| s.show_voice(&sound)).child(words).children(mark)
}

fn small(k: &Kit, key: &str, label: &str, help: &str, main: bool, press: impl Fn(&mut EditorState, &mut Tx) + 'static) -> El {
    Button::new(label)
        .variant(if main { ButtonVariant::Contrast } else { ButtonVariant::Neutral })
        .control_size(ControlSize::Small)
        .help(help)
        .on_press(press)
        .build(k)
        .key(key)
}

fn shown_view(doc: &VoicesDoc, shown: &Shown, s: &EditorState, k: &'static Kit) -> El {
    let (name, _) = name_of(&shown.sound);
    let playing = s.playing.as_deref() == Some(shown.sound.as_str());
    let time = if playing { s.play_time } else { None };
    let place = without_ending(&shown.sound).trim_end_matches("_own").to_owned();
    let about = match (&shown.lips, shown.own) {
        (None, _) => "No lip sync yet: the mouth stays closed.".to_owned(),
        (Some(_), true) => format!("Yours, {:.1} seconds", shown.seconds),
        (Some(_), false) => format!("The game's own, {:.1} seconds", shown.seconds),
    };
    let file = shown.sound.clone();
    let head = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(icon_button(k, "voice-play", if playing { &theme::STOP } else { &theme::PLAY }, if playing { "Stop" } else { "Hear it" }, move |s, _| s.play_sound(&file)))
        .child(col().grow(1.0).min_w(0.0).child(heading(k, name).help(shown.sound.clone())).child(muted(k, about)))
        .child(mouth(k, time.and_then(|t| shown.at(t))));
    let words = TextArea::new(&doc.words)
        .label("What is said")
        .width(None)
        .auto_grow(2, 6)
        .on_edit_opt(|s: &mut EditorState| front(s).map(|d| &mut d.words))
        .build(k)
        .key("voice-words");
    let sound = shown.sound.clone();
    let make = small(k, "voice-make", if shown.lips.is_some() { "Make lip sync again" } else { "Make lip sync" }, "Listens to the recording and writes how the mouth moves", shown.lips.is_none(), move |s, _| {
        let words = front(s).map(|d| d.words.text.trim().to_owned()).filter(|w| !w.is_empty());
        s.make_lips(vec![(sound.clone(), words)]);
    });
    let at = place.clone();
    let replace = small(k, "voice-replace", "Replace recording…", "Another recording for the same place: WAV, MP3, OGG, FLAC or M4A", false, move |s, tx| {
        let words = front(s).map(|d| d.words.text.trim().to_owned()).filter(|w| !w.is_empty());
        choose_recording(tx, at.clone(), words);
    });
    let back = shown.own.then(|| small(k, "voice-back", "Take it out of my mod", "The game's own is used again, if there is one", false, move |s, _| s.take_voice_away(&place)));
    let body = col()
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .child(head)
        .child(col().w_full().gap(4.0).child(muted(k, "What is said")).child(words))
        .child(hint(k, "The words help to find the sounds, and are the subtitle. Leave them empty for another language: then the sounds alone are heard."))
        .child(row().w_full().gap(6.0).flex_wrap().child(make).child(replace).children(back))
        .child(line(k))
        .child(timeline(shown, doc.wide, time, k));
    theme::scrolling(k, "voice-shown", body)
}

/// How far a mouth is open and how wide it is for a sound, both from 0 to 1.
fn shape_of(sound: &str) -> (f32, f32) {
    match sound {
        "aa" | "aa2" | "ay" | "aw" => (1.0, 0.75),
        "ae" => (0.8, 0.95),
        "ah" | "ax" | "ax2" | "hh" | "h" | "hh2" => (0.5, 0.7),
        "ao" | "oy" => (0.75, 0.5),
        "ow" => (0.55, 0.4),
        "uw" | "uh" | "w" => (0.3, 0.3),
        "eh" | "ey" => (0.5, 0.9),
        "ih" | "ih2" | "iy" | "y" => (0.3, 1.0),
        "er" | "er2" | "r" => (0.35, 0.5),
        "b" | "p" | "m" => (0.0, 0.7),
        "f" | "v" => (0.1, 0.75),
        "sh" | "zh" | "ch" | "jh" => (0.25, 0.45),
        "<sil>" => (0.0, 0.8),
        _ => (0.22, 0.75),
    }
}

/// A small mouth that speaks along.
fn mouth(k: &Kit, sound: Option<&str>) -> El {
    let (open, wide) = sound.map_or((0.0, 0.8), shape_of);
    let (w, h) = (44.0, 28.0);
    let around = |a: f32, b: f32| -> Vec<[f32; 2]> {
        (0..=32).map(|i| i as f32 / 32.0 * std::f32::consts::TAU).map(|t| [w / 2.0 + t.cos() * a, h / 2.0 + t.sin() * b]).collect()
    };
    let (a, b) = (8.0 + wide * 11.0, 1.0 + open * 9.5);
    let shape = Shape::new().fill(around(a, b), k.c.bg_deep).stroke_with(around(a, b), true, 2.6, LineCap::Round, k.c.text_accent);
    el().size(w, h).help("How the mouth stands while it plays").child(canvas(shape).size(w, h))
}

/// The recording in rows, like lines of a text: words, loudness, how far the mouth is open.
fn timeline(shown: &Shown, wide: f32, time: Option<f32>, k: &'static Kit) -> El {
    const WORDS: f32 = 22.0;
    const WAVE: f32 = 40.0;
    const MOUTH: f32 = 18.0;
    const HEIGHT: f32 = WORDS + WAVE + MOUTH;
    if shown.seconds > LONGEST {
        return hint(k, "This is too long to be shown.");
    }
    let words = shown.lips.as_ref().map_or(&[][..], |l| &l.words);
    let mut out = col().key("voice-lanes").w_full().gap(10.0).on_layout(|s: &mut EditorState, [_, _, w, _]| {
        if let Some(d) = front(s) {
            d.wide = w;
        }
    });
    let second = wide / ROW_SECONDS;
    for r in 0..(shown.seconds / ROW_SECONDS).ceil().max(1.0) as usize {
        let from = r as f32 * ROW_SECONDS;
        // where a time from `a` to `b` is in this row
        let part = |a: f32, b: f32| {
            let (a, b) = (((a - from) * second).max(0.0), ((b - from) * second).min(wide));
            (b > a).then_some((a, b))
        };
        let mut shape = Shape::new();
        let step = second / PEAKS as f32;
        for (i, peak) in shown.peaks.iter().skip(r * ROW_SECONDS as usize * PEAKS).take(ROW_SECONDS as usize * PEAKS).enumerate() {
            let h = (peak * (WAVE - 8.0)).max(1.0);
            let x = i as f32 * step;
            let y = WORDS + (WAVE - h) / 2.0;
            shape = shape.rect([x, y, step * 0.6, h], k.c.text_faint);
        }
        for p in words.iter().flat_map(|w| &w.phonemes) {
            if let Some((a, b)) = part(p.start, p.end) {
                let h = 2.0 + shape_of(&p.name).0 * (MOUTH - 6.0);
                shape = shape.rect([a, HEIGHT - 2.0 - h, (b - a - 0.5).max(0.5), h], k.c.text_accent);
            }
        }
        if let Some(t) = time.filter(|t| (from..from + ROW_SECONDS).contains(t)) {
            shape = shape.rect([(t - from) * second, 0.0, 1.5, HEIGHT], k.c.text_base);
        }
        let mut lane = el().key(format!("voice-lane-{r}")).w_full().h(HEIGHT).radius(k.radius.sm).fill(k.c.bg_deep).clip_soft(0.0);
        lane = lane.child(canvas(shape).absolute(0.0, 0.0).size(wide, HEIGHT));
        for (n, word) in words.iter().enumerate() {
            if word.text == "-" {
                continue; // a sound that belongs to no word
            }
            // a word is as wide as the time to the next one, if that is not far
            let next = words.get(n + 1).map_or(shown.seconds, |w| w.start).min(word.end + 0.4);
            let Some((a, b)) = part(word.start, next.max(word.end)).filter(|_| word.start >= from) else { continue };
            let (sound, start) = (shown.sound.clone(), word.start);
            let said = text(word.text.clone()).font(k.ty.ui_compact).color(k.c.text_base).truncate();
            lane = lane.child(
                row()
                    .key(format!("word-{r}-{n}"))
                    .absolute(a, 0.0)
                    .size(b - a, WORDS)
                    .px(2.0)
                    .center_y()
                    .radius(k.radius.xs)
                    .hover(k.c.hover)
                    .help(word.text.clone())
                    .on_press(move |s: &mut EditorState| s.play_sound_from(&sound, start))
                    .child(said),
            );
        }
        out = out.child(lane);
    }
    let note = if words.is_empty() { String::new() } else { "Click a word to hear it from there. The red bars show how far the mouth opens.".into() };
    col().w_full().gap(8.0).child(out).child(hint(k, note).color(k.c.text_faint))
}

// ---------------------------------------------------------------- the voice of a line in a conversation

/// What the panel of a conversation says about the voice of a line. `said` are the line's words.
pub fn line_voice(s: &EditorState, k: &'static Kit, dialogue: &str, line: i32, woman: bool, said: &str) -> Option<El> {
    let place = voices::place_of(dialogue, line, woman)?;
    let said = Some(bck_voice::words::without_notes(said)).filter(|t| !t.is_empty())?;
    let voice = voices::voice_at(&s.vfs, &place);
    let own = is_own(&s.vfs, &s.settings.mod_folder, &place);
    let who = if woman { "Voice to a woman" } else { "Voice" };
    let key = |what: &str| format!("line-voice-{what}-{}", u8::from(woman));
    let (words, warn) = match &voice {
        None if woman => ("None: a woman reads this line without hearing it.", true),
        None => ("None: the line is only read.", false),
        Some(v) if !v.lips => ("The mouth stays closed: no lip sync.", true),
        Some(_) if own => ("Yours, with lip sync", false),
        Some(_) => ("The game's own", false),
    };
    let mut buttons = row().gap(6.0).center_y();
    if let Some(v) = &voice {
        let (file, sound) = (v.sound.clone(), v.sound.clone());
        buttons = buttons.child(icon_button(k, &key("hear"), &theme::PLAY, "Hear it", move |s, _| s.play_sound(&file)));
        if own {
            let place = place.clone();
            buttons = buttons.child(icon_button(k, &key("remove"), &theme::TRASH, "Take the recording out of your mod", move |s, _| s.take_voice_away(&place)));
        }
        if v.lips {
            buttons = buttons.child(small(k, &key("lips"), "Lip sync…", "Shows how the mouth moves", false, move |s, _| s.open_voices(Some(&sound))));
        } else {
            let words = said.clone();
            buttons = buttons.child(small(k, &key("make"), "Make lip sync", "Listens to the recording and writes how the mouth moves", true, move |s, _| s.make_lips(vec![(sound.clone(), Some(words.clone()))])));
        }
    }
    let label = if voice.is_some() { "Replace…" } else { "Add voice…" };
    buttons = buttons.child(small(k, &key("add"), label, "A recording: WAV, MP3, OGG, FLAC or M4A. The lips move to it by themselves", false, move |_, tx| choose_recording(tx, place.clone(), Some(said.clone()))));
    let color = if warn { k.c.warning.fg } else { k.c.text_muted };
    Some(
        col()
            .w_full()
            .gap(4.0)
            .child(row().w_full().gap(8.0).center_y().child(muted(k, who)).child(el().grow(1.0)).child(buttons))
            .child(muted(k, words).color(color).wrap_anywhere()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voices_have_names_people_know() {
        let name = |p: &str| name_of(p).0;
        assert_eq!(name_of("sound/character/dlg/santa monica/mercurio/line11_col_e.mp3"), ("mercurio, line 11".into(), "santa monica".into()));
        assert_eq!(name("sound/character/dlg/a/b/line5_col_f_own.wav"), "b, line 5 (to a woman)");
        assert_eq!(name("sound/character/male/target_reacquired_6.wav"), "target reacquired 6");
        assert!(is_recording(Path::new("a/b.MP3")) && !is_recording(Path::new("a.fbx")));
    }
}
