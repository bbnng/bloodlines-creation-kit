//! Models from other programs (FBX, OBJ, glTF) as models of the game, with their textures, saved
//! into a mod. The game's own model compiler, that comes with the Unofficial Patch's SDK, makes the
//! files; everything around it happens here.

mod arms;
mod blender;
mod body;
mod build;
mod finer;
mod fit;
mod flex;
mod graft;
mod icon;
mod join;
mod picture;
mod read;
mod scene;
mod texture;
mod tie;
mod weapon;

pub use arms::{arms_of, is_person, source_of};
pub use blender::{Look, Object, Parcel, model_parcel, write_glb};
pub use body::{Body, Face, Fitted, Hung, import_body};
pub use finer::Restored;
pub use icon::{icon, icon_files, own_icon};
pub use picture::{ENDINGS as PICTURE_ENDINGS, Poster, Replaced, is_picture, open_picture, png, poster_files, poster_width, replace_texture, restore_texture, texture_of, texture_picture};
pub use build::{Made, Options, Solid, find_compiler, import, model_path, name_problem, sdk_folders};
pub use read::{Picture, Source, SourceMaterial, Vertex, is_source, read};
pub use scene::{body_scene, look_scene, scene_of};
pub use weapon::{Hold, Role, Weapon, import_weapon};

/// Units of the game in a metre: characters are 72 high.
pub const UNITS_PER_METRE: f32 = 39.37;

/// `BCK_GAME` for tests that write mods into it: a copy with links to the game's folders, never the
/// game that somebody plays.
#[cfg(test)]
fn playground() -> std::path::PathBuf {
    let root = std::path::PathBuf::from(std::env::var("BCK_GAME").expect("BCK_GAME"));
    assert!(!root.join("Vampire.exe").exists(), "{} is a real game: this test writes into it", root.display());
    root
}
