//! Working with Bloodlines Mod Organizer: whether, and where it is.

use bck_vfs::{ORGANIZER_PROGRAM, started_from_it};
use rune::{El, FileDialogOptions, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Checkbox, Kit};

use crate::EditorState;
use crate::dialogs::{button, close};
use crate::state::Tone;
use crate::theme::{hint, line, muted};

const LABEL: &str = "Use Bloodlines Mod Organizer integration";

/// The mods are other ones now, so everything is read again.
fn change(s: &mut EditorState, change: impl FnOnce(&mut EditorState)) {
    if s.unsaved() > 0 {
        s.tell(Tone::Info, "Save changes first", "Switching mod organizer integration requires reloading game files.");
        return;
    }
    change(s);
    s.settings.save();
    s.reload();
}

fn choose_program(tx: &mut Tx) {
    let options = FileDialogOptions { title: format!("Locate {ORGANIZER_PROGRAM}"), ..Default::default() };
    tx.open_file(options, |s: &mut EditorState, answer, _| match answer {
        Ok(Some(file)) if file.file_name().is_some_and(|n| n.eq_ignore_ascii_case(ORGANIZER_PROGRAM)) => change(s, |s| {
            s.settings.organizer = Some(file);
            s.settings.organizer_off = false;
        }),
        Ok(Some(_)) => s.tell(Tone::Bad, "Wrong executable", format!("Please select {ORGANIZER_PROGRAM}.")),
        Ok(None) => {}
        Err(e) => s.tell(Tone::Bad, "Could not open file picker", e.to_string()),
    });
}

pub fn view(s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) {
    let found = s.organizer();
    let state = match &found {
        _ if s.settings.organizer_off => "Disabled".to_owned(),
        Some(o) => format!("Profile: {}", o.profile),
        None => "Not found".to_owned(),
    };
    let about = match &found {
        _ if s.settings.organizer_off => "Reading mods directly from the game directory.",
        Some(_) if started_from_it() => "Launched from Bloodlines Mod Organizer with active virtual filesystem.",
        Some(o) if o.program.is_none() => "Mods detected, but the organizer executable was not found. Locate it below to enable Play map (F5).",
        Some(_) => "Mods are read, created, saved, and launched through Bloodlines Mod Organizer.",
        None => "No Bloodlines Mod Organizer instance found for this game folder. Launch BMO once or locate its executable below.",
    };
    let switch = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(
            Checkbox::new(!s.settings.organizer_off)
                .on_toggle(|s: &mut EditorState| change(s, |s| s.settings.organizer_off = !s.settings.organizer_off))
                .build(k)
                .label(LABEL)
                .key("organizer-on"),
        )
        .child(text(LABEL).font(k.ty.ui_compact).color(k.c.text_base))
        .child(el().grow(1.0))
        .child(muted(k, state));
    let place = match found.and_then(|o| o.program).or_else(|| s.settings.organizer.clone()) {
        Some(p) => p.display().to_string(),
        None => format!("{ORGANIZER_PROGRAM} not located"),
    };
    let program = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(el().grow(1.0).min_w(0.0).child(muted(k, place).truncate()))
        .child(button(k, "Browse\u{2026}", ButtonVariant::Neutral, false, |_, tx| choose_program(tx)));
    rune_kit::Dialog::new("organizer", "Mod Organizer")
        .open(true)
        .on_close(close)
        .width(540.0)
        .fit()
        .body_padded(true)
        .child(col().w_full().gap(14.0).child(switch).child(hint(k, about)).child(line(k)).child(program))
        .build(k, layer);
}
