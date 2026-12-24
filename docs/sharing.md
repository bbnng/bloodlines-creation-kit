# Sharing your mod

[← User Guide](README.md)

A mod is a single self-contained folder. Packaging it for other players just means zipping that folder up cleanly.

## Pre-release checklist

- [ ] All changes are saved.
- [ ] **Tools > Check map** and **Tools > Check scripts** report no issues in your mod.
- [ ] You tested the mod end-to-end on a **new game** or a save from before entering any edited maps.
- [ ] You have the rights to redistribute every bundled asset (models, textures, audio, voices).

## Setting metadata in `mod.ini`

Choose **Tools > Show the mod's folder** and open `mod.ini` in Notepad (or any text editor). Fill in or add your mod's
details:

```ini
[mod]
name = The Lost Watch
version = 1.0
author = Your name
description = A small quest in the Surfside Diner.
```

## Creating the zip archive

1. In the Explorer window opened by **Tools > Show the mod's folder**, navigate up one level so you can see your mod's
   folder itself.
2. Right-click the folder and select **Compress to ZIP file** (Windows 11) or **Send to > Compressed (zipped) folder**
   (Windows 10).

Inside the resulting zip, there should be a single top-level folder matching your mod name, with `mod.ini` directly
inside it. From there you can upload it to [Nexus Mods](https://www.nexusmods.com/vampirebloodlines) or wherever you
prefer.

## Sample install notes

Feel free to copy and adapt this snippet for your mod page:

> **Requirements:** Unofficial Patch and the latest
> [Bloodlines Script Extender (BLSE)](https://github.com/bbnng/bloodlines-script-extender/releases).
>
> **Installation:** Extract the zip into `Bin\loader\blse\mods` in your Bloodlines game folder, or install the zip
> directly through Bloodlines Mod Organizer.
>
> **Uninstall:** Delete the mod's folder from `Bin\loader\blse\mods`.
>
> Start a new game or load a save from before you first visited the edited maps. If a save contains custom items added
> by this mod, keep the mod enabled or the save will fail to load.

## Mod compatibility

Multiple mods can safely edit the same map, dialogue, or item because the editor saves granular patches. Conflicts only
occur when two mods modify the **exact same field** (for example, both changing the Katana's price).

Load order in **Tools > Mods…** decides conflicts: mods lower in the list take priority.

Use **Tools > Conflicts between mods** to inspect any overlaps between your enabled mods.

To keep your mod compatible with others:

- Only modify what your mod actually needs.
- Prefix custom entity names, quest titles, and global variables (`G.*`) with your mod's name or tag.
- Avoid editing vanilla hub scripts under `python/` whenever possible, since those are replaced as whole files. See
  [Data files and scripts](scripts.md#python-scripts).

## Releasing updates

- Bump the `version` field in `mod.ini`.
- Do not rename items or quests that players may already have in existing saves.
- Do not remove custom items from a released mod, as saves referencing them will no longer load.
