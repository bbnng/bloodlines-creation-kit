//! Makes what `hear::bands` sees of many sounds into one file, to teach the recogniser from.
//! `bands <list of files> <out>`: `<out>.bin` holds i16 (value times 8000), `<out>.txt` the file,
//! where it begins and how many rows it has.

use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use bck_voice::audio::Sound;
use bck_voice::hear::{BANDS, bands};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let list = std::fs::read_to_string(&args[0]).unwrap();
    let files: Vec<&str> = list.lines().filter(|l| !l.is_empty()).collect();
    let out = Mutex::new((std::io::BufWriter::new(std::fs::File::create(format!("{}.bin", args[1])).unwrap()), String::new(), 0usize, 0usize));
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let ending = file.rsplit('.').next().unwrap_or("");
                    let sound = std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| Sound::read(b, ending));
                    let seen = sound.map(|s| bands(&s));
                    let mut o = out.lock().unwrap();
                    match seen {
                        Ok(seen) => {
                            let bytes: Vec<u8> = seen.iter().flat_map(|v| ((v * 8000.0).clamp(-32000.0, 32000.0) as i16).to_le_bytes()).collect();
                            o.0.write_all(&bytes).unwrap();
                            let rows = seen.len() / BANDS;
                            let line = format!("{file}|{}|{rows}\n", o.2);
                            o.1 += &line;
                            o.2 += rows;
                        }
                        Err(e) => {
                            o.3 += 1;
                            eprintln!("{file}: {e}");
                        }
                    }
                }
            });
        }
    });
    let o = out.into_inner().unwrap();
    std::fs::write(format!("{}.txt", args[1]), &o.1).unwrap();
    println!("{} files, {} rows, {} cannot be read", files.len(), o.2, o.3);
}
