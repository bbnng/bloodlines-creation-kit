//! Playing the game's sounds, with what Windows brings for it.

use std::path::{Path, PathBuf};

use bck_project::voices;
use bck_vfs::{VfsSource, VirtualFs};
use rune::Tx;

use crate::EditorState;
use crate::docs::Doc;
use crate::state::Tone;

pub fn is_sound(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.ends_with(".wav") || p.ends_with(".mp3")
}

/// The voice of a line of a conversation, if it has one.
pub fn voice(vfs: &VirtualFs, dialogue: &str, line: i32, woman: bool) -> Option<String> {
    Some(voices::voice_at(vfs, &voices::place_of(dialogue, line, woman)?)?.sound)
}

/// One command to Windows' media control; the answer, or what went wrong.
#[cfg(windows)]
fn media(command: &str) -> Result<String, String> {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn mciSendStringW(command: *const u16, answer: *mut u16, size: u32, window: isize) -> u32;
        fn mciGetErrorStringW(code: u32, text: *mut u16, size: u32) -> i32;
    }
    if crate::settings::is_picture_run() {
        return Ok(String::new());
    }
    let wide: Vec<u16> = command.encode_utf16().chain([0]).collect();
    let mut text = [0u16; 256];
    let words = |t: &[u16]| String::from_utf16_lossy(&t[..t.iter().position(|c| *c == 0).unwrap_or(t.len())]);
    // SAFETY: `wide` ends with a zero and `text` is as long as said.
    let code = unsafe { mciSendStringW(wide.as_ptr(), text.as_mut_ptr(), text.len() as u32, 0) };
    if code == 0 {
        return Ok(words(&text));
    }
    // SAFETY: as above.
    unsafe { mciGetErrorStringW(code, text.as_mut_ptr(), text.len() as u32) };
    Err(words(&text))
}

#[cfg(not(windows))]
fn media(_: &str) -> Result<String, String> {
    Err("Sounds can only be played on Windows.".into())
}

/// The sound as a file of its own: sounds in the game's packs are copied out.
fn file_of(vfs: &VirtualFs, path: &str) -> Result<PathBuf, String> {
    if let Some(VfsSource::Loose { disk_path, .. }) = vfs.get(path).map(|e| &e.source) {
        return Ok(disk_path.clone());
    }
    let bytes = vfs.read(path).map_err(|e| e.to_string())?;
    let folder = std::env::temp_dir().join("BloodlinesCreationKit");
    let end = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("wav");
    let file = folder.join(format!("sound.{end}"));
    std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&file, bytes)).map_err(|e| e.to_string())?;
    Ok(file)
}

fn start(vfs: &VirtualFs, path: &str) -> Result<(), String> {
    let _ = media("close bck"); // nothing to close is fine; it also lets go of the last file
    let file = file_of(vfs, path)?;
    media(&format!("open \"{}\" type mpegvideo alias bck", file.display()))?;
    if std::env::args().any(|a| a == "--inspect-socket") {
        media("setaudio bck off")?; // a test operates the window: nobody wants to hear that
    }
    media("play bck").map(drop)
}

/// Lets go of the sound, also of its file.
pub fn stop(s: &mut EditorState) {
    let _ = media("close bck");
    s.playing = None;
}

impl EditorState {
    /// Plays a sound of the game; again while it plays stops it.
    pub fn play_sound(&mut self, path: &str) {
        let running = media("status bck mode").is_ok_and(|m| m == "playing");
        if running && self.playing.as_deref() == Some(path) {
            let _ = media("close bck");
            self.playing = None;
            return;
        }
        self.play_sound_from(path, 0.0);
    }

    /// While a window shows where the sound is, it is drawn again and again.
    pub fn follow_sound(&mut self, tx: &mut Tx) -> bool {
        let shown = matches!(self.front_doc(), Some(Doc::Voices(_)));
        if self.playing.is_none() || !shown {
            return self.play_time.take().is_some();
        }
        if media("status bck mode").is_ok_and(|m| m == "playing") {
            self.play_time = media("status bck position").ok().and_then(|p| p.parse::<f32>().ok()).map(|ms| ms / 1000.0);
            tx.wake_after(std::time::Duration::from_millis(33));
        } else {
            self.playing = None;
            self.play_time = None;
        }
        true
    }

    /// Plays a sound from a moment in it, in seconds.
    pub fn play_sound_from(&mut self, path: &str, from: f32) {
        self.playing = Some(path.to_owned());
        let jump = |()| if from > 0.0 { media(&format!("play bck from {}", (from * 1000.0) as u32)).map(drop) } else { Ok(()) };
        if let Err(e) = start(&self.vfs, path).and_then(jump) {
            self.playing = None;
            self.tell(Tone::Bad, "Cannot play this sound", format!("{path}\n{e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opens sounds of every sort the game has, without playing them aloud (`BCK_GAME`).
    #[test]
    #[ignore = "needs the game"]
    fn real_sounds_open() {
        let root = PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let all: Vec<String> = vfs.entries().map(|e| e.path.clone()).filter(|p| is_sound(p)).collect();
        let (mut good, mut bad) = (0, Vec::new());
        for path in all.iter().step_by(all.len() / 60) {
            let _ = media("close bck");
            let file = file_of(&vfs, path).unwrap();
            let opened = media(&format!("open \"{}\" type mpegvideo alias bck", file.display()));
            match opened.and_then(|_| media("status bck length")) {
                Ok(length) if length != "0" => good += 1,
                other => bad.push(format!("{path}: {other:?}")),
            }
        }
        let _ = media("close bck");
        println!("{} sounds; {good} open, {} do not: {:#?}", all.len(), bad.len(), bad);
        assert!(good > bad.len() * 10);
        assert!(voice(&vfs, "dlg/santa monica/mercurio.dlg", 11, false).is_some());
    }
}
