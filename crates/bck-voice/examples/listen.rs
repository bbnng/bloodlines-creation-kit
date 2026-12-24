//! Listens to many sounds: `listen <list> <out>`, the list with lines `file|what is said` (nothing
//! after the bar: without a line). Out comes `file|by text|fit|word:sound,start,end;sound,...|word:...`

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use bck_voice::audio::Sound;
use bck_voice::listen::listen;
use bck_voice::words::SOUNDS;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let list = std::fs::read_to_string(&args[0]).unwrap();
    let files: Vec<(&str, &str)> = list.lines().filter_map(|l| l.split_once('|')).collect();
    let (out, next) = (Mutex::new(String::new()), AtomicUsize::new(0));
    let begun = std::time::Instant::now();
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some((file, text)) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let sound = std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| Sound::read(b, file.rsplit('.').next().unwrap_or("")));
                    let Ok(sound) = sound else { continue };
                    let heard = listen(&sound, (!text.is_empty()).then_some(text));
                    let words = heard.words.iter().map(|w| {
                        let said: Vec<String> = w.said.iter().map(|s| format!("{},{:.2},{:.2}", SOUNDS[usize::from(s.sound)], s.start, s.end)).collect();
                        format!("|{}:{}", w.text.replace([':', '|'], ""), said.join(";"))
                    });
                    let line = format!("{file}|{}|{:.3}{}\n", u8::from(heard.by_text), heard.fit, words.collect::<String>());
                    out.lock().unwrap().push_str(&line);
                }
            });
        }
    });
    std::fs::write(&args[1], &*out.lock().unwrap()).unwrap();
    println!("{} sounds in {:?}", files.len(), begun.elapsed());
}
