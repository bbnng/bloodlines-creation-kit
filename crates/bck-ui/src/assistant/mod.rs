//! AI assistants working in the editor. They get tools ([`tools`]) that do what the menus and panels
//! do, on the same state: the user sees every change at once and can take it back.

mod args;
mod character_tools;
mod file_tools;
mod guide;
mod map_tools;
mod model_tools;
mod voice_tools;
mod picture;
mod picture_tools;
mod item_tools;
mod quest_tools;
mod tools;

use std::path::PathBuf;
use std::process::Command as Process;

use bck_mcp::link::{Guest, Host, Job};
use bck_mcp::{Ask, Reply, Worker};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Checkbox, Kit};

use crate::EditorState;
use crate::dialogs::{self, Dialog};
use crate::settings::{self, Settings, find_game};
use crate::state::Tone;
use crate::theme::{heading, hint, line, muted, plural};

/// How a tool ends: with an answer, or with more to do once the editor has loaded what it is loading.
pub enum Step {
    Done(Reply),
    Then(Box<dyn FnOnce(&mut EditorState) -> Outcome>),
}

pub type Outcome = Result<Step, String>;

fn then(next: impl FnOnce(&mut EditorState) -> Outcome + 'static) -> Outcome {
    Ok(Step::Then(Box::new(next)))
}

fn done(value: serde_json::Value) -> Outcome {
    Ok(Step::Done(Reply::data(&value)))
}

/// Seconds the status bar says what an assistant just did.
const SHOWN: f64 = 6.0;

#[derive(Default)]
pub struct Assistant {
    host: Option<Host>,
    waiting: Option<(Job, Box<dyn FnOnce(&mut EditorState) -> Outcome>)>,
    /// What was done last, and until when to say so.
    last: Option<(String, f64)>,
}

/// Where the window says how to reach it.
fn link_file() -> Option<PathBuf> {
    settings::folder().map(|f| f.join("assistant.txt"))
}

impl EditorState {
    /// Lets assistants in, or shuts the door, as the settings say.
    pub fn open_to_assistants(&mut self) {
        self.assistant.host = None;
        let (Some(waker), Some(file)) = (self.waker(), link_file()) else { return };
        if !self.settings.assistants || !self.settings.keep {
            return;
        }
        match Host::open(file, move || waker()) {
            Ok(host) => self.assistant.host = Some(host),
            Err(e) => self.tell(Tone::Bad, "Failed to start MCP bridge", e.to_string()),
        }
    }

    /// Does what assistants asked for. Runs with every frame.
    pub fn assist(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        // Not while something loads, and not while the user is moving something.
        while self.busy.is_none() && self.mouse.transform.is_none() {
            let (job, outcome) = if let Some((job, next)) = self.assistant.waiting.take() {
                (job, next(self))
            } else if let Some(job) = self.assistant.host.as_ref().and_then(Host::next) {
                if let Ask::Call { tool, .. } = &job.ask {
                    self.assistant.last = Some((tools::title(tool).to_owned(), now + SHOWN));
                    tx.wake_after(std::time::Duration::from_secs_f64(SHOWN + 0.05));
                }
                let outcome = tools::begin(self, &job.ask);
                (job, outcome)
            } else {
                break;
            };
            match outcome {
                Ok(Step::Then(next)) => self.assistant.waiting = Some((job, next)),
                Ok(Step::Done(reply)) => job.answer(reply),
                Err(e) => job.answer(Reply::error(e)),
            }
            self.refresh();
            changed = true;
        }
        if self.assistant.last.as_ref().is_some_and(|l| l.1 <= now) {
            self.assistant.last = None;
            changed = true;
        }
        changed
    }

    /// For the status bar.
    pub fn assistant_status(&self) -> Option<String> {
        let connected = self.assistant.host.as_ref().is_some_and(|h| h.guests() > 0);
        match &self.assistant.last {
            Some((what, _)) => Some(format!("AI: {what}")),
            None => connected.then(|| "AI connected".to_owned()),
        }
    }

    /// Does something to the end, without a window.
    fn assist_now(&mut self, ask: &Ask) -> Reply {
        self.refresh_shapes(); // a window does this with each picture
        let mut outcome = tools::begin(self, ask);
        loop {
            match outcome {
                Ok(Step::Then(next)) => outcome = next(self),
                Ok(Step::Done(reply)) => return reply,
                Err(e) => return Reply::error(e),
            }
        }
    }
}

// ------------------------------------------------------------------ the process with `--mcp`

/// Passes the work on to the open window, or does it itself if there is none.
#[derive(Default)]
struct Go {
    window: Option<Guest>,
    own: Option<EditorState>,
}

impl Go {
    fn own(&mut self) -> &mut EditorState {
        self.own.get_or_insert_with(|| {
            let mut s = EditorState::default();
            s.settings = Settings::load();
            s.settings.keep = false; // what the user set stays theirs
            let given = std::env::args().skip_while(|a| a != "--game").nth(1).map(PathBuf::from);
            if let Some(game) = given.or_else(|| s.settings.game.clone()).or_else(find_game) {
                s.mount(game);
            }
            s
        })
    }
}

impl Worker for Go {
    fn work(&mut self, ask: Ask) -> Reply {
        // Work that no file has yet stays where it is.
        let own_work = self.own.as_ref().map_or(0, EditorState::unsaved);
        if own_work == 0 {
            if self.window.as_ref().is_some_and(|w| !w.is_there()) {
                self.window = None;
            }
            if self.window.is_none() {
                self.window = link_file().and_then(|f| Guest::visit(&f));
            }
        }
        if let Some(window) = &mut self.window {
            self.own = None;
            match window.ask(&ask) {
                Ok(reply) => return reply,
                // The window was closed meanwhile. Looking again does no harm.
                Err(e) if e.kind() != std::io::ErrorKind::WouldBlock && e.kind() != std::io::ErrorKind::TimedOut && tools::only_looks(&ask) => {
                    self.window = None;
                }
                Err(e) => {
                    self.window = None;
                    return Reply::error(format!("The editor's window did not answer ({e}). It may have been closed, or something may be in its way. Look at get_status before you repeat a change."));
                }
            }
        }
        self.own().assist_now(&ask)
    }
}

impl Drop for Go {
    fn drop(&mut self) {
        if let Some(own) = self.own.as_mut().filter(|s| s.unsaved() > 0) {
            own.leave_unsaved();
        }
    }
}

/// Serves one assistant over standard input and output until it leaves.
pub fn serve() {
    bck_mcp::serve(std::io::stdin().lock(), std::io::stdout(), tools::offer(), || Box::new(Go::default()));
}

/// Opens the window for the user, on the given map and with the chosen mod.
fn open_window(settings: &Settings, map: Option<&str>) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut window = Process::new(program);
    window.arg("--");
    if let Some(game) = &settings.game {
        window.arg("--game").arg(game);
    }
    if !settings.mod_folder.is_empty() {
        window.args(["--mod", &settings.mod_folder]);
    }
    if let Some(map) = map {
        window.args(["--map", map]);
    }
    // Its output must not get between the messages to the assistant.
    let nothing = std::process::Stdio::null;
    window.stdin(nothing()).stdout(nothing()).stderr(nothing()).spawn().map(drop).map_err(|e| e.to_string())
}

// ------------------------------------------------------------------------------ the dialog

fn program() -> String {
    std::env::current_exe().map_or_else(|_| "bck-app.exe".into(), |p| p.display().to_string())
}

fn claude_command() -> String {
    format!("claude mcp add --scope user bloodlines -- \"{}\" --mcp", program())
}

fn general_config() -> String {
    let server = serde_json::json!({ "mcpServers": { "bloodlines": { "command": program(), "args": ["--mcp"] } } });
    serde_json::to_string_pretty(&server).unwrap_or_default()
}

pub fn view(s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) {
    let on = s.settings.assistants;
    let guests = s.assistant.host.as_ref().map_or(0, Host::guests);
    let state = match (on, guests) {
        (false, _) => "Disabled".to_owned(),
        (true, 0) => "No clients connected".to_owned(),
        (true, n) => format!("{} connected", plural(n, "client")),
    };
    let copy = |label: &str, what: fn() -> String| {
        dialogs::button(k, label, ButtonVariant::Neutral, false, move |s, tx| {
            tx.copy(what());
            s.tell(Tone::Good, "Copied", "");
        })
    };
    let way = |title: &str, about: &str, button: El| {
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(col().grow(1.0).min_w(0.0).gap(2.0).child(heading(k, title)).child(hint(k, about)))
            .child(button)
    };
    let switch = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(
            Checkbox::new(on)
                .on_toggle(|s: &mut EditorState| {
                    s.settings.assistants = !s.settings.assistants;
                    s.settings.save();
                    s.open_to_assistants();
                })
                .build(k)
                .label("Allow AI assistants in this window")
                .key("assistants-on"),
        )
        .child(text("Allow AI assistants in this window").font(k.ty.small).color(k.c.text_base))
        .child(el().grow(1.0))
        .child(muted(k, state));
    let body = col()
        .w_full()
        .gap(14.0)
        .child(hint(k, "Connect an MCP-compatible AI assistant to inspect maps, place entities, write dialogues, and edit items live in this window. All edits can be undone normally."))
        .child(switch)
        .child(line(k))
        .child(way("Claude Code", "Run once in a terminal to register the MCP server.", copy("Copy command", claude_command)))
        .child(way("Other MCP clients", "For Claude Desktop, Cursor, and other MCP clients, add this to your MCP config.", copy("Copy JSON", general_config)));
    rune_kit::Dialog::new("assistants", "AI assistants")
        .open(true)
        .on_close(dialogs::close)
        .width(520.0)
        .fit()
        .body_padded(true)
        .child(body)
        .build(k, layer);
}

impl EditorState {
    pub fn show_assistants(&mut self) {
        self.dialog = Some(Dialog::Assistants);
    }
}

#[cfg(test)]
mod tests;
