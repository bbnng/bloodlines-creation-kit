//! Models that were imported come in again by themselves when their files change: export once more
//! in Blender, or save a texture, and the game's model follows. Pictures do the same.
//! Open scripts and other texts follow too when another program writes them.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use bck_formats::text::decode;
use bck_import::{Picture, Source};
use rune::Tx;

use crate::EditorState;
use crate::docs::Doc;
use crate::import_dialog::Recipe;
use crate::picture_dialog::To;
use crate::state::{Tone, file_of};
use crate::text_doc::News;

/// Seconds between two looks at the files.
const EVERY: f64 = 1.0;

/// When a file was written and how large it is, if it is there.
pub type Stamp = Option<(SystemTime, u64)>;

pub fn stamp(file: &Path) -> Stamp {
    let about = std::fs::metadata(file).ok()?;
    Some((about.modified().ok()?, about.len()))
}

/// What files made.
enum Made {
    Model(Box<Recipe>),
    Picture(To),
}

/// Files that made something in the mod.
pub struct Watched {
    made: Made,
    mod_folder: String,
    /// The model's file, then its textures.
    files: Vec<PathBuf>,
    known: Vec<Stamp>,
    /// How they were a moment ago, if that is new: another program may still be writing.
    fresh: Option<Vec<Stamp>>,
}

impl Watched {
    pub fn makes(&self, model: &str) -> bool {
        let Made::Model(recipe) = &self.made else { return false };
        let own = |name: &str| bck_import::model_path(name).trim_end_matches(".mdl").to_owned();
        // an item has several models that begin alike
        model.starts_with(&own(&recipe.name)) || recipe.body.as_ref().is_some_and(|b| b.from == model)
    }

    pub fn is_for_texture(&self, texture: &str) -> bool {
        matches!(&self.made, Made::Picture(To::Texture(t)) if t == texture)
    }

    /// Whether the files are other ones than before and stay as they are.
    fn is_new(&mut self, now: Vec<Stamp>) -> bool {
        if now == self.known || now.first().is_none_or(Option::is_none) {
            self.fresh = None;
            return false;
        }
        if self.fresh.as_ref() != Some(&now) {
            self.fresh = Some(now);
            return false;
        }
        self.fresh = None;
        self.known = now;
        true
    }
}

impl EditorState {
    /// From now on changes of these files are brought in.
    pub fn keep_watch(&mut self, recipe: &Recipe, source: &Source) {
        let textures = source.materials.iter().filter_map(|m| if let Some(Picture::File(p)) = &m.picture { Some(p.clone()) } else { None });
        let files: Vec<PathBuf> = std::iter::once(recipe.file.clone()).chain(textures).collect();
        let mut known: Vec<Stamp> = files.iter().map(|f| stamp(f)).collect();
        // as it was when it was read: it can have changed while the window was open
        if let Some((_, read)) = self.last_read.as_ref().filter(|r| r.0 == recipe.file) {
            known[0] = *read;
        }
        self.watched.retain(|w| !matches!(&w.made, Made::Model(r) if r.is_for_the_same(recipe)));
        self.watched.push(Watched { made: Made::Model(Box::new(recipe.clone())), mod_folder: self.settings.mod_folder.clone(), files, known, fresh: None });
    }

    /// The same for a picture.
    pub fn watch_picture(&mut self, file: &Path, to: &To) {
        let same = |a: &To| match (a, to) {
            (To::Poster(a), To::Poster(b)) => a.name == b.name,
            _ => a == to,
        };
        self.watched.retain(|w| !matches!(&w.made, Made::Picture(t) if same(t)));
        let known = vec![stamp(file)];
        self.watched.push(Watched { made: Made::Picture(to.clone()), mod_folder: self.settings.mod_folder.clone(), files: vec![file.to_owned()], known, fresh: None });
    }

    fn look_at_texts(&mut self) {
        let mut news = Vec::new();
        for doc in &mut self.docs {
            let name = doc.name().to_owned();
            let Doc::Text(d) = doc else { continue };
            let Some(file) = file_of(&self.settings, &self.vfs, &d.path) else { continue };
            let now = stamp(&file);
            let Some(before) = d.disk.replace(now) else { continue };
            if before != now && let Ok(bytes) = std::fs::read(&file) {
                news.push((name, d.written_outside(&decode(&bytes))));
            }
        }
        for (name, what) in news {
            match what {
                News::None => {}
                News::Taken => self.tell(Tone::Info, format!("Reloaded {name}"), "Updated from disk after external modification."),
                News::Clash => self.tell(Tone::Bad, format!("{name} modified externally"), "You have unsaved changes here too. Saving will overwrite the external changes."),
            }
        }
    }

    pub fn look_at_files(&mut self, now: f64, tx: &mut Tx) {
        let texts = self.docs.iter().any(|d| matches!(d, Doc::Text(_)));
        if (self.watched.is_empty() && !texts) || now < self.watch_at {
            return;
        }
        self.watch_at = now + EVERY;
        tx.wake_after(Duration::from_secs_f64(EVERY + 0.02));
        if self.busy.is_some() || self.dialog.is_some() {
            return;
        }
        self.look_at_texts();
        let folder = self.settings.mod_folder.clone();
        let changed = self.watched.iter_mut().filter(|w| w.mod_folder == folder).find_map(|w| {
            let now = w.files.iter().map(|f| stamp(f)).collect();
            w.is_new(now).then_some(&*w)
        });
        match changed.map(|w| (&w.made, &w.files)) {
            Some((Made::Model(recipe), _)) => {
                let recipe = Recipe::clone(recipe);
                self.import_changed(recipe);
            }
            Some((Made::Picture(to), files)) => {
                let (to, file) = (to.clone(), files[0].clone());
                self.picture_again(file, to, true, |_| {});
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_counts_when_it_is_written_to_the_end() {
        let at = |n: u64| Some((SystemTime::UNIX_EPOCH + Duration::from_secs(n), n * 10));
        let recipe = Recipe::new("a.glb".into(), "m/a".into());
        let mut w = Watched { made: Made::Model(Box::new(recipe)), mod_folder: "m".into(), files: vec!["a.glb".into(), "a.png".into()], known: vec![at(1), at(1)], fresh: None };
        assert!(!w.is_new(vec![at(1), at(1)]));
        // growing, then done
        assert!(!w.is_new(vec![at(2), at(1)]) && !w.is_new(vec![at(3), at(1)]) && w.is_new(vec![at(3), at(1)]));
        assert!(!w.is_new(vec![at(3), at(1)]));
        // away for a moment, and only the texture
        assert!(!w.is_new(vec![None, at(1)]) && !w.is_new(vec![None, at(1)]));
        assert!(!w.is_new(vec![at(3), at(4)]) && w.is_new(vec![at(3), at(4)]));
    }
}
