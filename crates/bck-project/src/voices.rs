//! Voices: which sound the game plays for a line, bringing in a recording, and the file that moves
//! the lips to it.
//!
//! For a line of a conversation the game looks for `line<n>_col_<c>` beside the others: first a
//! `.vcd` (a small scene that names the sound), then an `.mp3`, then a `.wav`. A scene names a
//! `.wav` but gets the `.mp3` of that name if there is one. The lips are in the `.lip` beside the
//! sound.

use std::path::{Path, PathBuf};

use bck_formats::lip::LipFile;
use bck_formats::text;
use bck_vfs::{VirtualFs, mod_dir};
use bck_voice::audio::Sound;
use bck_voice::lips::lip_file;
use bck_voice::listen::listen;

use crate::export::load_dialogue;
use crate::mod_files::{clean_mod_folder, write_into_mod};

/// The voice of a line, as the game finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    pub sound: String,
    /// Whether lips move to it.
    pub lips: bool,
}

/// What came of a recording or of listening to one.
#[derive(Debug, Clone)]
pub struct VoiceReport {
    pub sound: String,
    pub seconds: f32,
    /// Whether what is said is what was written.
    pub by_text: bool,
    pub notes: Vec<String>,
}

/// The place of a line's voice, without an ending. The game plays a woman's own only if the line has
/// other words for her, and then no other.
pub fn place_of(dialogue: &str, line: i32, woman: bool) -> Option<String> {
    let folder = dialogue.get(..dialogue.len().checked_sub(4)?)?;
    Some(format!("sound/character/{folder}/line{line}_col_{}", if woman { 'f' } else { 'e' }))
}

fn without_ending(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |p| p.0)
}

pub fn is_sound(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.starts_with("sound/") && (p.ends_with(".wav") || p.ends_with(".mp3"))
}

fn read_text(vfs: &VirtualFs, path: &str) -> Option<String> {
    vfs.read(path).ok().map(|b| text::decode(&b))
}

/// The line of a scene that names its sound, and the sound.
fn sound_in(scene: &str) -> Option<(usize, &str)> {
    let lines = || scene.lines().enumerate();
    let speak = lines().find(|l| l.1.trim_start().starts_with("event speak"))?.0;
    let (at, line) = lines().skip(speak).find(|l| l.1.trim_start().starts_with("param "))?;
    Some((at, line.split('"').nth(1)?))
}

/// The sound at a place (without an ending), as the game finds it.
pub fn voice_at(vfs: &VirtualFs, place: &str) -> Option<Voice> {
    let there = |p: String| vfs.get(&p).map(|e| e.path.clone());
    let by_scene = read_text(vfs, &format!("{place}.vcd")).and_then(|scene| {
        let named = format!("sound/{}", sound_in(&scene)?.1.replace('\\', "/"));
        there(format!("{}.mp3", without_ending(&named))).or_else(|| there(named))
    });
    let sound = by_scene.or_else(|| there(format!("{place}.mp3"))).or_else(|| there(format!("{place}.wav")))?;
    let lips = vfs.get(&format!("{}.lip", without_ending(&sound))).is_some();
    Some(Voice { sound, lips })
}

/// What is said in a sound: the line of the conversation it belongs to, or the subtitle it has.
pub fn words_of(vfs: &VirtualFs, sound: &str) -> Option<String> {
    let place = without_ending(sound);
    let of_line = || {
        let (folder, name) = place.strip_prefix("sound/character/")?.rsplit_once('/')?;
        let (line, column) = name.strip_prefix("line")?.split_once("_col_")?;
        let file = load_dialogue(vfs, &format!("{folder}.dlg")).ok()?;
        let row = &file.rows[file.index_of(line.parse().ok()?)?];
        let said = if column.starts_with('f') { row.female_text() } else { row.male_text() };
        Some(bck_voice::words::without_notes(said))
    };
    let of_file = || {
        let file = LipFile::parse(&vfs.read(&format!("{place}.lip")).ok()?)?;
        Some(file.captions.into_iter().next().map_or(file.text, |c| c.text))
    };
    of_line().or_else(of_file).filter(|t| !t.is_empty())
}

/// Who speaks: as the other lines of the conversation say, or the name of its file.
fn speaker_of(vfs: &VirtualFs, sound: &str) -> String {
    let speaker = |path: &str| LipFile::parse(&vfs.read(path).ok()?).map(|f| f.speaker).filter(|s| !s.is_empty());
    if let Some(name) = speaker(&format!("{}.lip", without_ending(sound))) {
        return name;
    }
    let folder = sound.rsplit_once('/').map_or("", |f| f.0);
    let first = format!("{folder}/line1_col_e.lip");
    speaker(&first).unwrap_or_else(|| {
        let name = folder.rsplit('/').next().unwrap_or_default().replace('_', " ");
        name.split(' ').map(|w| w.get(..1).unwrap_or_default().to_uppercase() + w.get(1..).unwrap_or_default()).collect::<Vec<_>>().join(" ")
    })
}

/// A scene for a sound of another length: everything in it comes sooner or later by as much.
fn scene_for(scene: Option<&str>, sound: &str, seconds: f32, speaker: &str) -> String {
    let named = sound.strip_prefix("sound/").unwrap_or(sound);
    let Some((scene, at)) = scene.and_then(|s| Some((s, sound_in(s)?.0))) else {
        return format!(
            "// Choreo version 1\r\nactor \"{speaker}\"\r\n{{\r\n  channel \"Speech\"\r\n  {{\r\n    event speak \"NPC Line\"\r\n    {{\r\n      time 0.000000 {seconds:.6}\r\n      param \"{named}\"\r\n      param2 \"70dB\"\r\n      fixedlength\r\n    }}\r\n  }}\r\n}}\r\n\r\nfps 60\r\nsnap off\r\n"
        );
    };
    let times = |line: &str| -> Option<(f32, f32)> {
        let mut numbers = line.trim().strip_prefix("time ")?.split_whitespace().map(str::parse);
        Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
    };
    // the time of the sound stands just before its name
    let old = scene.lines().take(at).filter_map(times).last().map_or(0.0, |t| t.1 - t.0);
    let longer = if old > 0.05 { seconds / old } else { 1.0 };
    let mut out = String::new();
    for (i, line) in scene.lines().enumerate() {
        let space = &line[..line.len() - line.trim_start().len()];
        match times(line) {
            _ if i == at => out += &format!("{space}param \"{named}\""),
            // below zero: the event has no end
            Some((a, b)) => out += &format!("{space}time {:.6} {:.6}", a * longer, if b < 0.0 { b } else { b * longer }),
            None => out += line,
        }
        out += "\r\n";
    }
    out
}

fn own_folder(vfs: &VirtualFs, mod_folder: &str) -> Result<PathBuf, String> {
    let root = vfs.mounted_root.as_deref().ok_or("Open the game folder first.")?;
    Ok(mod_dir(root, clean_mod_folder(mod_folder)?))
}

/// The files that this mod can have at a place.
fn own_files(own: &Path, place: &str) -> Vec<PathBuf> {
    let ends = ["mp3", "wav", "lip", "vcd"];
    let all = ["", "_own"].iter().flat_map(|more| ends.iter().map(move |e| own.join(format!("{place}{more}.{e}"))));
    all.filter(|f| f.is_file()).collect()
}

/// Whether the mod itself has a voice there.
pub fn is_own(vfs: &VirtualFs, mod_folder: &str, place: &str) -> bool {
    own_folder(vfs, mod_folder).is_ok_and(|own| !own_files(&own, place).is_empty())
}

/// Takes the mod's own voice away, so that the game's is heard again.
pub fn remove_voice(vfs: &VirtualFs, mod_folder: &str, place: &str) -> Result<(), String> {
    for file in own_files(&own_folder(vfs, mod_folder)?, place) {
        std::fs::remove_file(&file).map_err(|e| format!("Cannot remove `{}`: {e}", file.display()))?;
    }
    Ok(())
}

fn hear(sound: &Sound, words: Option<&str>, notes: &mut Vec<String>) -> bck_voice::listen::Heard {
    let heard = listen(sound, words);
    let loud = sound.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if heard.words.is_empty() {
        notes.push("Nobody seems to speak in this recording, so the lips stay closed.".into());
    } else if loud < 0.08 {
        notes.push("The recording is very quiet.".into());
    }
    if let Some(words) = words.filter(|w| !heard.by_text && !heard.words.is_empty() && !bck_voice::words::is_foreign(w)) {
        let short = match words.char_indices().nth(60) {
            Some((end, _)) => format!("{} …", words[..end].rsplit_once(' ').map_or(&words[..end], |w| w.0)),
            None => words.to_owned(),
        };
        notes.push(format!("The recording does not seem to say \u{201c}{short}\u{201d}. The lips follow what is heard."));
    }
    heard
}

/// Brings a recording into the mod as the voice at a place, with lips. `words` are what is said.
pub fn add_voice(vfs: &VirtualFs, mod_folder: &str, place: &str, file: &Path, words: Option<&str>) -> Result<VoiceReport, String> {
    let own = own_folder(vfs, mod_folder)?;
    let ending = file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let bytes = std::fs::read(file).map_err(|e| format!("Cannot read `{}`: {e}", file.display()))?;
    let sound = Sound::read(bytes.clone(), &ending)?;
    let mut notes = Vec::new();
    let heard = hear(&sound, words, &mut notes);
    let speaker = speaker_of(vfs, &format!("{place}.wav"));
    // the scene as the game or another mod has it, not one made here before
    let below = |end: &str| vfs.has_below(&format!("{place}.{end}"), &own);
    let scene = below("vcd").then(|| vfs.read_below(&format!("{place}.vcd"), &own).ok().map(|b| text::decode(&b))).flatten();
    remove_voice(vfs, mod_folder, place)?;

    let as_it_is = ending == "mp3" && bytes.windows(2).take(200_000).any(|w| w[0] == 0xFF && w[1] & 0xE6 == 0xE2);
    // an mp3 below would be played instead of a wav of the same name
    let other_name = !as_it_is && below("mp3");
    let name = if other_name { format!("{place}_own") } else { place.to_owned() };
    let (path, bytes) = if as_it_is {
        (format!("{name}.mp3"), bytes)
    } else {
        let rate = if matches!(sound.rate, 11_025 | 22_050 | 44_100) { sound.rate } else { 44_100 };
        (format!("{name}.wav"), sound.at_rate(rate).to_wav())
    };
    let mut files = vec![(path.clone(), bytes)];
    if other_name || scene.is_some() {
        let scene = scene_for(scene.as_deref(), &format!("{name}.wav"), sound.seconds(), &speaker);
        files.push((format!("{place}.vcd"), scene.into_bytes()));
    }
    let lips = lip_file(&heard, words.unwrap_or_default(), &speaker);
    files.push((format!("{name}.lip"), lips.write()));
    notes.extend(write_into_mod(vfs, mod_folder, &files)?.notes);
    Ok(VoiceReport { sound: path, seconds: sound.seconds(), by_text: heard.by_text, notes })
}

/// Listens to a sound the game has already and writes the lips for it into the mod.
pub fn make_lips(vfs: &VirtualFs, mod_folder: &str, sound: &str, words: Option<&str>) -> Result<VoiceReport, String> {
    let path = vfs.get(sound).map(|e| e.path.clone()).ok_or_else(|| format!("The game has no {sound}."))?;
    let bytes = vfs.read(&path).map_err(|e| e.to_string())?;
    let read = Sound::read(bytes, path.rsplit('.').next().unwrap_or_default())?;
    let mut notes = Vec::new();
    let heard = hear(&read, words, &mut notes);
    let lips = lip_file(&heard, words.unwrap_or_default(), &speaker_of(vfs, &path));
    notes.extend(write_into_mod(vfs, mod_folder, &[(format!("{}.lip", without_ending(&path)), lips.write())])?.notes);
    Ok(VoiceReport { sound: path, seconds: read.seconds(), by_text: heard.by_text, notes })
}

/// The sounds of a mod with a voice but no lips: of conversations and of characters.
pub fn without_lips(vfs: &VirtualFs, mod_folder: &str) -> Vec<String> {
    let Ok(own) = own_folder(vfs, mod_folder) else { return Vec::new() };
    let mut out: Vec<String> = vfs
        .entries()
        .filter(|e| is_sound(&e.path) && e.path.to_ascii_lowercase().starts_with("sound/character/") && e.source.disk_path().starts_with(&own))
        .map(|e| e.path.clone())
        .filter(|p| vfs.get(&format!("{}.lip", without_ending(p))).is_none())
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: &str = "// Choreo version 1\nactor \"Barabus\"\n{\n  channel \"Speech\"\n  {\n    event speak \"NPC Line\"\n    {\n      time 0.000000 2.000000\n      param \"character/dlg/a/b/line5_col_e.wav\"\n      param2 \"70dB\"\n    }\n  }\n  channel \"Gestures\"\n  {\n    event gesture \"x\"\n    {\n      time 1.000000 -1.000000\n      param \"wave\"\n    }\n  }\n}\n";

    #[test]
    fn a_scene_gets_the_new_length() {
        let new = scene_for(Some(SCENE), "sound/character/dlg/a/b/line5_col_e_own.wav", 3.0, "B");
        assert_eq!(sound_in(&new).unwrap().1, "character/dlg/a/b/line5_col_e_own.wav");
        assert!(new.contains("time 0.000000 3.000000") && new.contains("time 1.500000 -1.000000") && new.contains("param \"wave\""));
        let made = scene_for(None, "sound/x.wav", 1.5, "Jack");
        assert_eq!(sound_in(&made).unwrap().1, "x.wav");
        assert!(made.contains("actor \"Jack\"") && made.contains("time 0.000000 1.500000"));
    }

    fn tone(seconds: f32) -> Vec<u8> {
        let samples = (0..(seconds * 22_050.0) as usize).map(|i| (i as f32 * 0.05).sin() * 0.4).collect();
        Sound { rate: 22_050, samples }.to_wav()
    }

    #[test]
    fn a_recording_becomes_what_the_game_plays() {
        let root = std::env::temp_dir().join(format!("bck_voice_test_{}", std::process::id()));
        let game = root.join("Vampire/sound/character/dlg/a/b");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(root.join("Bin/loader/blse/mods")).unwrap();
        std::fs::create_dir_all(root.join("Vampire/dlg/a")).unwrap();
        std::fs::write(root.join("Vampire/dlg/a/b.dlg"), "{ 5 }{ [calm]Hello. }{ Hello, girl. }{ # }{ }{ }\r\n{ 9 }{ New. }{ New. }{ # }{ }{ }\r\n").unwrap();
        std::fs::write(game.join("line5_col_e.mp3"), b"mp3").unwrap();
        std::fs::write(game.join("line5_col_e.vcd"), SCENE).unwrap();
        let mine = root.join("mine.wav");
        std::fs::write(&mine, tone(3.0)).unwrap();
        let mount = || {
            let mut vfs = VirtualFs::new();
            vfs.mount_game_dir(&root, None).unwrap();
            vfs
        };
        let old = place_of("dlg/a/b.dlg", 5, false).unwrap();
        let new = place_of("dlg/a/b.dlg", 9, false).unwrap();
        let vfs = mount();
        assert_eq!(voice_at(&vfs, &old).unwrap(), Voice { sound: format!("{old}.mp3"), lips: false });
        assert_eq!(voice_at(&vfs, &new), None);
        assert_eq!(words_of(&vfs, &format!("{old}.mp3")).as_deref(), Some("Hello."));

        // the game's mp3 stays, so the scene names another file
        add_voice(&vfs, "m", &old, &mine, Some("Hello.")).unwrap();
        add_voice(&vfs, "m", &new, &mine, None).unwrap();
        let vfs = mount();
        assert_eq!(voice_at(&vfs, &old).unwrap(), Voice { sound: format!("{old}_own.wav"), lips: true });
        assert_eq!(voice_at(&vfs, &new).unwrap(), Voice { sound: format!("{new}.wav"), lips: true });
        assert!(read_text(&vfs, &format!("{old}.vcd")).unwrap().contains("time 0.000000 3.000000"));
        assert!(is_own(&vfs, "m", &old) && vfs.get(&format!("{new}.vcd")).is_none());

        // again with another length: it is still the game's scene that is changed
        std::fs::write(&mine, tone(1.0)).unwrap();
        add_voice(&vfs, "m", &old, &mine, None).unwrap();
        let vfs = mount();
        assert!(read_text(&vfs, &format!("{old}.vcd")).unwrap().contains("time 0.500000 -1.000000"));
        remove_voice(&vfs, "m", &old).unwrap();
        assert_eq!(voice_at(&mount(), &old).unwrap().sound, format!("{old}.mp3"));

        // a sound that came without lips
        let mods = root.join("Bin/loader/blse/mods/m/sound/character/dlg/a/b");
        std::fs::write(mods.join("line7_col_e.wav"), tone(1.0)).unwrap();
        let vfs = mount();
        let missing = without_lips(&vfs, "m");
        assert_eq!(missing, ["sound/character/dlg/a/b/line7_col_e.wav"]);
        make_lips(&vfs, "m", &missing[0], None).unwrap();
        assert!(without_lips(&mount(), "m").is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
