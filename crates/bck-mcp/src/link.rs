//! The way from the process an assistant started to the window the user works in.
//!
//! The window listens on this computer only. Its port and a secret stand in a file in the user's own
//! folder: whoever can read that is a program of the user. A web page can reach the port but does not
//! know the secret.

use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Result, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::{Ask, Reply};

const KNOCK: Duration = Duration::from_secs(3);
/// Longer than anything the editor does; after that something is in its way.
const PATIENCE: Duration = Duration::from_secs(120);
const SECRET: usize = 48;

/// Something an assistant wants from the window.
pub struct Job {
    pub ask: Ask,
    reply: Sender<Reply>,
}

impl Job {
    pub fn answer(self, reply: Reply) {
        let _ = self.reply.send(reply); // nobody waits any more: fine
    }
}

/// The window's end. Closes when it is dropped.
pub struct Host {
    file: PathBuf,
    address: SocketAddr,
    note: String,
    closed: Arc<AtomicBool>,
    guests: Arc<AtomicUsize>,
    jobs: Receiver<Job>,
}

fn secret() -> Result<String> {
    let mut bytes = [0u8; SECRET / 2];
    getrandom::fill(&mut bytes).map_err(|e| Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Host {
    /// Starts to listen and says so in `file`. `wake` is called when there is a new job.
    pub fn open(file: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let secret = secret()?;
        let note = format!("{} {secret}", address.port());
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(&file, &note)?;
        let (closed, guests) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let (new_jobs, jobs) = channel();
        let (is_closed, count, wake) = (closed.clone(), guests.clone(), Arc::new(wake));
        thread::spawn(move || {
            for guest in listener.incoming().flatten() {
                if is_closed.load(Ordering::SeqCst) {
                    return;
                }
                let (secret, jobs, count, wake) = (secret.clone(), new_jobs.clone(), count.clone(), wake.clone());
                thread::spawn(move || {
                    if let Ok(reader) = let_in(guest, &secret) {
                        count.fetch_add(1, Ordering::SeqCst);
                        wake();
                        let _ = entertain(reader, &jobs, &*wake); // ends when the guest leaves
                        count.fetch_sub(1, Ordering::SeqCst);
                        wake();
                    }
                });
            }
        });
        Ok(Self { file, address, note, closed, guests, jobs })
    }

    pub fn next(&self) -> Option<Job> {
        self.jobs.try_recv().ok()
    }

    /// How many assistants are connected.
    pub fn guests(&self) -> usize {
        self.guests.load(Ordering::SeqCst)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.address, KNOCK); // lets the listener see it
        // A window opened later may have put its own note there.
        if std::fs::read_to_string(&self.file).is_ok_and(|n| n == self.note) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

/// Lets a guest in that knows the secret. It has little time and little room to say it.
fn let_in(guest: TcpStream, secret: &str) -> Result<BufReader<TcpStream>> {
    guest.set_read_timeout(Some(KNOCK))?;
    guest.set_nodelay(true)?;
    let mut said = [0u8; SECRET + 1];
    (&guest).read_exact(&mut said)?;
    let wrong = said.iter().zip(secret.bytes().chain([b'\n'])).fold(0, |all, (a, b)| all | (a ^ b));
    if wrong != 0 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    guest.set_read_timeout(None)?;
    (&guest).write_all(b"ok\n")?;
    Ok(BufReader::new(guest))
}

fn entertain(mut reader: BufReader<TcpStream>, jobs: &Sender<Job>, wake: &dyn Fn()) -> Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let ask = serde_json::from_str(&line).ok().and_then(|v| from_json(&v)).ok_or(ErrorKind::InvalidData)?;
        let (reply, answer) = channel();
        jobs.send(Job { ask, reply }).map_err(|_| ErrorKind::BrokenPipe)?;
        wake();
        let answer = answer.recv().map_err(|_| ErrorKind::BrokenPipe)?;
        let mut out = answer.to_json().to_string();
        out.push('\n');
        reader.get_mut().write_all(out.as_bytes())?;
    }
}

fn to_json(ask: &Ask) -> Value {
    match ask {
        Ask::Call { tool, arguments } => json!({ "tool": tool, "arguments": arguments }),
        Ask::Read { uri } => json!({ "uri": uri }),
    }
}

fn from_json(value: &Value) -> Option<Ask> {
    if let Some(uri) = value["uri"].as_str() {
        return Some(Ask::Read { uri: uri.to_owned() });
    }
    Some(Ask::Call { tool: value["tool"].as_str()?.to_owned(), arguments: value["arguments"].as_object()?.clone() })
}

/// The assistant's end.
pub struct Guest(BufReader<TcpStream>);

impl Guest {
    /// Goes to the open window. `None` if there is none.
    pub fn visit(file: &Path) -> Option<Self> {
        let note = std::fs::read_to_string(file).ok()?;
        let (port, secret) = note.trim().split_once(' ')?;
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port.parse().ok()?));
        let stream = match TcpStream::connect_timeout(&address, KNOCK) {
            Ok(stream) => stream,
            Err(e) => {
                // The window ended without taking its note along. Knocking takes a while, so this
                // should not happen with every call.
                if e.kind() == ErrorKind::ConnectionRefused && std::fs::read_to_string(file).is_ok_and(|n| n == note) {
                    let _ = std::fs::remove_file(file);
                }
                return None;
            }
        };
        stream.set_nodelay(true).ok()?;
        stream.set_read_timeout(Some(KNOCK)).ok()?;
        (&stream).write_all(format!("{secret}\n").as_bytes()).ok()?;
        let mut guest = Self(BufReader::new(stream));
        let mut hello = String::new();
        guest.0.read_line(&mut hello).ok()?;
        guest.0.get_ref().set_read_timeout(Some(PATIENCE)).ok()?;
        (hello == "ok\n").then_some(guest)
    }

    /// Whether the window is still there.
    pub fn is_there(&self) -> bool {
        let stream = self.0.get_ref();
        let _ = stream.set_nonblocking(true);
        let there = match stream.peek(&mut [0]) {
            Ok(n) => n > 0,
            Err(e) => e.kind() == ErrorKind::WouldBlock,
        };
        stream.set_nonblocking(false).is_ok() && there
    }

    pub fn ask(&mut self, ask: &Ask) -> Result<Reply> {
        self.0.get_mut().write_all(format!("{}\n", to_json(ask)).as_bytes())?;
        let mut line = String::new();
        if self.0.read_line(&mut line)? == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let reply = serde_json::from_str(&line).ok().and_then(|v| Reply::from_json(&v));
        reply.ok_or_else(|| ErrorKind::InvalidData.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guest_needs_the_secret_and_gets_answers() {
        let file = std::env::temp_dir().join(format!("bck-link-{}.txt", std::process::id()));
        assert!(Guest::visit(&file).is_none());
        let (wake, woken) = channel();
        let host = Host::open(file.clone(), move || wake.send(()).unwrap_or(())).unwrap();
        let note = std::fs::read_to_string(&file).unwrap();

        // a web page: knows neither the secret nor how to talk
        for try_it in ["POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n".to_owned(), format!("{}\n", "0".repeat(SECRET))] {
            let mut stream = TcpStream::connect(host.address).unwrap();
            stream.write_all(try_it.as_bytes()).unwrap();
            let mut said = Vec::new();
            let _ = stream.read_to_end(&mut said);
            assert!(said.is_empty());
        }
        assert!(host.next().is_none() && host.guests() == 0);

        let ask = Ask::Call { tool: "t".into(), arguments: json!({ "a": "ä\n" }).as_object().unwrap().clone() };
        let (visit, asked) = (file.clone(), ask.clone());
        let guest = thread::spawn(move || {
            let mut guest = Guest::visit(&visit).unwrap();
            let replies = [guest.ask(&asked).unwrap(), guest.ask(&Ask::Read { uri: "x://y".into() }).unwrap()];
            (guest, replies)
        });
        let mut done = 0;
        while done < 2 {
            woken.recv_timeout(Duration::from_secs(10)).unwrap();
            while let Some(job) = host.next() {
                assert_eq!(job.ask, if done == 0 { ask.clone() } else { Ask::Read { uri: "x://y".into() } });
                job.answer(if done == 0 { Reply::text("one") } else { Reply::error("two") });
                done += 1;
            }
        }
        let (guest, replies) = guest.join().unwrap();
        assert_eq!(replies, [Reply::text("one"), Reply::error("two")]);
        assert!(guest.is_there() && host.guests() == 1);

        // a window opened later keeps its note when the first one closes
        let later = Host::open(file.clone(), || ()).unwrap();
        drop(host);
        assert_ne!(std::fs::read_to_string(&file).unwrap(), note);
        drop(later);
        assert!(!file.exists() && Guest::visit(&file).is_none());

        // a window that crashed: its note goes with the first try
        std::fs::write(&file, note).unwrap();
        assert!(Guest::visit(&file).is_none() && !file.exists());
    }
}
