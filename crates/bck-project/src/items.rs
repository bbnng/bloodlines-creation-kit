//! New items: a class of its own that behaves like one of the game's (`blse/items.txt`) and reads
//! its data from its own file (`vdata/items/<class>.txt`).

use std::path::Path;

use bck_formats::vdata::validate_blse_item_classname;
use bck_formats::{keyvalues, text};
use bck_vfs::VirtualFs;

use crate::mod_files::{
    ExportReport, clean_mod_folder, create_mod_ini, encode, mods_with, read_text, switched_off_note, write_file,
};

/// Classes BLSE cannot copy (its `docs/python/items.md`).
const NO_TEMPLATES: [&str; 18] = [
    "item_container",
    "item_container_animated",
    "item_container_lock",
    "item_container_one_item_filtered",
    "item_d_holy_light",
    "item_g_astrolite",
    "item_g_keyring",
    "item_i_written",
    "item_p_occult_regen",
    "item_w_chang_energy_ball",
    "item_w_chang_ghost",
    "item_w_flamethrower",
    "item_w_mingxiao_melee",
    "item_w_mingxiao_tentacle",
    "item_w_remington_m_700",
    "item_w_torch",
    "item_w_tzimisce_melee",
    "item_w_unarmed",
];

/// The item class a data file belongs to: `vdata/items/item_w_katana.txt` -> `item_w_katana`.
pub fn item_class_of(vfs_path: &str) -> Option<String> {
    let path = vfs_path.to_ascii_lowercase();
    let class = path.strip_prefix("vdata/items/")?.strip_suffix(".txt")?;
    validate_blse_item_classname(class).ok().map(|()| class.to_owned())
}

/// Why this item cannot be the base of a new one, if so.
pub fn template_problem(class: &str) -> Option<String> {
    NO_TEMPLATES.contains(&class).then(|| format!("BLSE cannot base new items on {class}. Pick another item."))
}

/// `(class, template)` pairs of a `blse/items.txt`.
pub(crate) fn registered(items_txt: &str) -> impl Iterator<Item = (&str, &str)> {
    items_txt.lines().filter_map(|line| {
        let line = line.split('#').next().unwrap_or("").split("//").next().unwrap_or("");
        let mut words = line.split_whitespace();
        Some((words.next()?, words.next()?))
    })
}

/// The new items of all mods: their class and the one they behave like.
pub fn new_items(vfs: &VirtualFs) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for m in vfs.current_blse_mods() {
        let Ok(Some(list)) = read_text(&m.path.join("blse/items.txt")) else { continue };
        for (class, like) in registered(&list) {
            let (class, like) = (class.to_ascii_lowercase(), like.to_ascii_lowercase());
            // the file is what the game and the lists here read; a mod that is off has none
            if vfs.get(&format!("vdata/items/{class}.txt")).is_some() && !out.iter().any(|o| o.0 == class) {
                out.push((class, like));
            }
        }
    }
    out
}

/// The model an item has when it lies around, as its data says.
pub fn ground_model(nodes: &[keyvalues::Node]) -> Option<String> {
    let model = nodes.iter().find(|n| n.is_block())?.get("playermodel")?.trim().replace('\\', "/");
    (model.to_ascii_lowercase().ends_with(".mdl") && !crate::item_form::is_nothing(&model)).then_some(model)
}

/// Why a new item cannot have this class name, if so.
pub fn class_problem(vfs: &VirtualFs, class: &str) -> Option<String> {
    if let Err(e) = validate_blse_item_classname(class) {
        return Some(e);
    }
    if NO_TEMPLATES.contains(&class) || vfs.get(&format!("vdata/items/{class}.txt")).is_some() {
        return Some(format!("{class} exists already. Pick another name."));
    }
    vfs.current_blse_mods().iter().find_map(|m| {
        let list = read_text(&m.path.join("blse/items.txt")).ok()??;
        let taken = registered(&list).any(|(c, _)| c.eq_ignore_ascii_case(class));
        let has_file = m.path.join(format!("vdata/items/{class}.txt")).exists();
        (taken || has_file).then(|| format!("{class} exists already, in the mod {}.", m.folder_name))
    })
}

/// Creates a new item in a mod folder: a copy of `template`'s data under a new class.
/// `shown_name` is its name in the game (empty: the template's).
pub fn create_item(
    vfs: &VirtualFs,
    template: &str,
    class: &str,
    shown_name: &str,
    mod_folder: &str,
) -> Result<ExportReport, String> {
    let root = vfs.mounted_root.as_deref().ok_or("Open the game folder first.")?;
    let folder = clean_mod_folder(mod_folder)?;
    let class = class.trim();
    if let Some(problem) = class_problem(vfs, class).or_else(|| template_problem(template)) {
        return Err(problem);
    }
    let source = format!("vdata/items/{template}.txt");
    let bytes = vfs.read(&source).map_err(|e| format!("Cannot read {source}: {e}"))?;
    let shown_name = shown_name.trim();
    let data = if shown_name.is_empty() {
        bytes
    } else {
        let original = text::decode(&bytes);
        encode("in the item's name", &with_shown_name(&original, shown_name)?)?
    };

    let (mods, at) = mods_with(root, folder)?;
    let target = &mods[at];
    let list_path = target.path.join("blse").join("items.txt");
    let list = read_text(&list_path)?;
    let list = with_line(list.as_deref(), &format!("{class} {template}"));
    let list = encode("in blse/items.txt", &list)?;

    // The data first: a class without its file is the state the game cannot handle.
    let path = target.path.join(Path::new("vdata").join("items").join(format!("{class}.txt")));
    write_file(&path, &data)?;
    if let Err(e) = write_file(&list_path, &list) {
        let _ = std::fs::remove_file(&path); // written a moment ago, and useless on its own
        return Err(e);
    }
    create_mod_ini(root, target)?;
    let mut notes: Vec<String> = switched_off_note(target).into_iter().collect();
    notes.push("Saved games that hold this item need the mod from now on.".into());
    Ok(ExportReport { path, saved: 1, notes })
}

fn with_shown_name(data: &str, name: &str) -> Result<String, String> {
    if !keyvalues::is_writable(name) || name.contains(['\r', '\n']) {
        return Err("The name cannot contain quotes or line breaks.".into());
    }
    let nodes = keyvalues::parse(data).map_err(|e| format!("The template's file has a mistake: {e}"))?;
    let node = nodes.iter().flat_map(|n| n.children()).find(|n| n.named("printname") && !n.is_block());
    let node = node.ok_or("The template's file has no \"printname\", so the item cannot be named here.")?;
    Ok(keyvalues::with_value(data, node, name))
}

fn with_line(file: Option<&str>, line: &str) -> String {
    let Some(file) = file else {
        return format!("# New items: <class> <the game's item it behaves like>\r\n{line}\r\n");
    };
    let end = if file.contains("\r\n") || !file.contains('\n') { "\r\n" } else { "\n" };
    let gap = if file.is_empty() || file.ends_with('\n') { "" } else { end };
    format!("{file}{gap}{line}{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_item_never_touches_what_is_there() {
        let root = std::env::temp_dir().join(format!("bck-items-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |path: &str, bytes: &[u8]| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        };
        let mods = "Bin/loader/blse/mods";
        let katana: &[u8] = b"WeaponData\r\n{\r\n\t\"printname\"\t\"Katana\"\r\n\t\"description\"\t\"Caf\xe9\"\r\n}\r\n";
        write("Vampire/vdata/items/item_w_katana.txt", katana);
        // `item_w_kat` is part of a longer name, and the file is not UTF-8: neither must matter
        write(&format!("{mods}/mine/blse/items.txt"), b"# caf\xe9\nitem_w_kat_long item_w_katana");
        write(&format!("{mods}/other/vdata/items/item_w_taken.txt"), b"x");
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let read = |path: &str| std::fs::read(root.join(mods).join(path)).unwrap();

        let make = |class: &str, name: &str, folder: &str| create_item(&vfs, "item_w_katana", class, name, folder);
        let report = make("item_w_kat", "Old Blade", "mine").unwrap();
        assert!(report.path.ends_with("mine/vdata/items/item_w_kat.txt"));
        assert_eq!(read("mine/blse/items.txt"), b"# caf\xe9\nitem_w_kat_long item_w_katana\nitem_w_kat item_w_katana\n");
        let data = String::from_utf8_lossy(katana).replace("Katana", "Old Blade");
        assert_eq!(String::from_utf8_lossy(&read("mine/vdata/items/item_w_kat.txt")), data);

        for (class, folder) in [
            ("item_w_kat", "mine"),      // made a moment ago
            ("item_w_kat_long", "mine"), // registered
            ("item_w_taken", "mine"),    // another mod's file
            ("item_w_katana", "mine"),   // the game's
            ("item_W_x", "mine"),
            ("item_w_new", ""),
            ("item_w_new", "../out"),
        ] {
            assert!(make(class, "", folder).is_err(), "{class} {folder}");
        }
        assert!(make("item_w_new", "a \"b\"", "mine").is_err());
        assert!(create_item(&vfs, "item_w_torch", "item_w_new", "", "mine").is_err());
        make("item_w_new", "", "fresh").unwrap();
        assert_eq!(read("fresh/vdata/items/item_w_new.txt"), katana);
        assert!(root.join(mods).join("fresh/mod.ini").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
