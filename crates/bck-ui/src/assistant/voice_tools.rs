//! Tools for voices: recordings for lines, and lips that move to them.

use std::path::PathBuf;

use bck_formats::dlg::DlgFile;
use bck_mcp::{Nature, Tool};
use bck_project::voices::{place_of, voice_at, without_lips, words_of};
use serde_json::{Value, json};

use super::args::{Args, boolean, integer, object, string};
use super::tools::{Run, need_game, need_mod, tool};
use super::{Outcome, done, then};
use crate::EditorState;
use crate::docs::Doc;
use crate::voice_doc::is_recording;

pub fn tools() -> Vec<(Tool, Run)> {
    vec![
        tool("add_voice", "Give a line a voice", Nature::Outside, "Brings a recording (WAV, MP3, OGG, FLAC, M4A) into the chosen mod as the voice of a character's line in a conversation, and makes the lips move to it. The words are taken from the line. If the line has other words for a female player, the game plays only a second recording there (`to_a_woman`), or none. Instead of a line it can replace any sound of the game (`sound`), like what guards shout. Written right away.", object(&["file"], json!({
            "file": string("Full path of the recording on this computer"),
            "dialogue": string("Like dlg/santa monica/mercurio.dlg"),
            "line": integer("The number of the character's line"),
            "to_a_woman": boolean("The recording for a female player (usual: no)"),
            "sound": string("Instead of a line: the sound to replace, like sound/character/male/target_reacquired_6.wav"),
            "words": string("What is said, if it is not the line's text. In another language than English the sounds alone are heard"),
        })), add_voice),
        tool("make_lip_sync", "Make lip sync", Nature::Outside, "Listens to recordings the game or a mod has already and writes the .lip files that move the characters' mouths, into the chosen mod. For a line of a conversation, one sound, or without either for all recordings of the mod that have none. Also use it after the text of a voiced line has changed.", object(&[], json!({
            "dialogue": string("Like dlg/santa monica/mercurio.dlg"),
            "line": integer("The number of the character's line"),
            "to_a_woman": boolean("The recording for a female player (usual: no)"),
            "sound": string("Or a sound, like sound/character/dlg/my_mod/anna/line1_col_e.wav"),
            "words": string("What is said, if it is neither the line's text nor the subtitle it has"),
        })), make_lip_sync),
    ]
}

/// A conversation as it stands: open in the editor, or as the game has it.
fn conversation(s: &EditorState, path: &str) -> Result<DlgFile, String> {
    let open = s.docs.iter().find_map(|d| match d {
        Doc::Dialogue(d) if d.path.eq_ignore_ascii_case(path) => Some(d.file.clone()),
        _ => None,
    });
    open.map_or_else(|| bck_project::load_dialogue(&s.vfs, path), Ok)
}

/// Where the voice belongs (without an ending), and what is said there.
fn meant(s: &EditorState, a: &Args) -> Result<Option<(String, Option<String>)>, String> {
    let given = a.text("words").map(str::to_owned);
    if let Some(sound) = a.text("sound") {
        let sound = sound.replace('\\', "/");
        let sound = if sound.to_ascii_lowercase().starts_with("sound/") { sound } else { format!("sound/{sound}") };
        let place = sound.rsplit_once('.').map_or(sound.as_str(), |p| p.0).to_owned();
        return Ok(Some((place, given.or_else(|| words_of(&s.vfs, &sound)))));
    }
    let Some(path) = a.text("dialogue").map(|d| d.replace('\\', "/")) else { return Ok(None) };
    let line = a.whole("line").ok_or("`line` is the number of the character's line.")? as i32;
    let woman = a.flag("to_a_woman");
    let file = conversation(s, &path)?;
    let row = file.index_of(line).map(|i| &file.rows[i]).filter(|r| r.is_there()).ok_or_else(|| format!("{path} has no line {line}."))?;
    if !row.is_npc() {
        return Err(format!("Line {line} is not said by the character: only their lines are heard."));
    }
    let said = if woman { row.female_text() } else { row.male_text() };
    if woman && said == row.male_text() {
        return Err(format!("Line {line} has the same words for a woman, so the game plays the usual recording. Leave out `to_a_woman`."));
    }
    let place = place_of(&path, line, woman).ok_or("`dialogue` ends with .dlg.")?;
    Ok(Some((place, given.or_else(|| Some(bck_voice::words::without_notes(said)).filter(|t| !t.is_empty())))))
}

/// Whether a voice for the line leaves a female player without one: she gets other words, and no other recording.
fn mute_for_a_woman(s: &EditorState, a: &Args) -> bool {
    let (Some(path), Some(line), false) = (a.text("dialogue"), a.whole("line"), a.flag("to_a_woman")) else { return false };
    let path = path.replace('\\', "/");
    let Ok(file) = conversation(s, &path) else { return false };
    let Some(row) = file.index_of(line as i32).map(|i| &file.rows[i]) else { return false };
    row.female_text() != row.male_text() && place_of(&path, line as i32, true).is_some_and(|p| voice_at(&s.vfs, &p).is_none())
}

/// What became of the recordings.
fn result(s: &mut EditorState) -> Outcome {
    let all = std::mem::take(&mut s.made_voices);
    if let [Err(e)] = &all[..] {
        return Err(e.clone());
    }
    let one = |r: &Result<bck_project::voices::VoiceReport, String>| match r {
        Ok(r) => json!({ "sound": r.sound, "seconds": (r.seconds * 10.0).round() / 10.0, "lips_follow": if r.by_text { "the words" } else { "the sounds alone" }, "notes": r.notes }),
        Err(e) => json!({ "problem": e }),
    };
    let shown: Vec<Value> = all.iter().take(40).map(one).collect();
    done(json!({ "voices": shown, "count": all.len(), "note": "Written into the mod's folder. The game takes them when it is started again." }))
}

fn add_voice(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    need_mod(s)?;
    let file = PathBuf::from(a.need("file")?);
    if !is_recording(&file) || !file.is_file() {
        return Err(format!("{} is no recording that is there: WAV, MP3, OGG, FLAC or M4A.", file.display()));
    }
    let (place, words) = meant(s, a)?.ok_or("Either `dialogue` and `line`, or `sound`.")?;
    let other = mute_for_a_woman(s, a);
    s.made_voices.clear();
    s.bring_voice(place, file, words);
    then(move |s| {
        if let Some(Ok(made)) = s.made_voices.last_mut().filter(|_| other) {
            made.notes.push("The line has other words for a female player and no recording of them: she hears nothing. Add one with `to_a_woman`.".into());
        }
        result(s)
    })
}

fn make_lip_sync(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let folder = need_mod(s)?;
    let sounds = match meant(s, a)? {
        Some((place, words)) => {
            let voice = voice_at(&s.vfs, &place).ok_or_else(|| format!("There is no recording at {place}. add_voice brings one in."))?;
            vec![(voice.sound, words)]
        }
        None => without_lips(&s.vfs, &folder).into_iter().map(|p| (p, None)).collect(),
    };
    if sounds.is_empty() {
        return done(json!({ "voices": [], "note": "All recordings of the mod have lip sync." }));
    }
    s.made_voices.clear();
    s.make_lips(sounds);
    then(result)
}
