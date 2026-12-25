# Bloodlines Creation Kit

> **Alpha notice:** This editor is still in alpha. It has been tested extensively, including in-game, but you should
> still expect bugs and occasional breaking changes. Back up your mods regularly, and please
> [report any issues](https://github.com/bbnng/bloodlines-creation-kit/issues) you run into.

A modding editor for *Vampire: The Masquerade - Bloodlines*, built in the spirit of Skyrim's Creation Kit. Browse and
edit maps in 3D, write dialogues and quests, create items and NPCs, import custom assets, and test your changes directly
in the game without needing to write code.

![Bloodlines Creation Kit](docs/images/start-page.png)

**Your base game files are never modified.** Everything you create is saved into a separate
[Bloodlines Script Extender](https://github.com/bbnng/bloodlines-script-extender) (BLSE) mod folder at
`Bin\loader\blse\mods\<your mod>`. Disabling the mod restores the game to its original state. Most edits are stored as
minimal patches rather than full file copies, so multiple mods can edit the same map or dialogue without stepping on
each other.

## Requirements

- Windows 10 or 11 (64-bit) with a DirectX 12 capable GPU.
- *Vampire: The Masquerade - Bloodlines* with the **Unofficial Patch**.
- **Bloodlines SDK** by Psycho-A, available for free from
  [ModDB](https://www.moddb.com/mods/vtmb-unofficial-patch/downloads/bloodlines-sdk) or
  [Planet Vampire](https://planetvampire.freeforums.net/thread/219/bloodlines-sdk). Copy its `SDKBinaries` folder into
  your game directory next to `Vampire.exe`. The editor reads entity definitions from it and uses its tools when
  importing custom models.
- The latest version of [BLSE](https://github.com/bbnng/bloodlines-script-extender/releases). The editor can open
  without it, but the game requires BLSE to load your mods.

## Installation

Download the archive from the [releases page](https://github.com/bbnng/bloodlines-creation-kit/releases), extract it
anywhere, and run `bck-app.exe`. The editor detects your game installation automatically; if it cannot find it, use
**File > Choose game folder**. To uninstall, delete the extracted folder (editor settings are stored in
`%LOCALAPPDATA%\BloodlinesCreationKit`).

## Documentation

**[Read the user guide](docs/README.md)** for installation instructions, a
[step-by-step first mod tutorial](docs/first-mod.md) with screenshots, topic guides for every editor tool, packaging
instructions, and troubleshooting. The guide is also bundled with the download and available inside the editor under
**Help > Guide**.

## Quick start

1. Click **Start a mod…** on the start page and name your mod.
2. Open a map, such as *Santa Monica (Hub)*.
3. Use **Edit > Add character…**, pick an appearance, and place the NPC in the level. Configure their name, behavior,
   and dialogue in the right-hand panel.
4. Click **Save**, then **Play** to launch the game straight into that map.

## Features

| Feature | Description |
|---|---|
| **Maps** | View every map with lighting, props, NPCs, and decals. Move, rotate, duplicate, delete, and place entities, and wire up entity connections (for example, opening a door and playing a sound only if the player has a key). |
| **Conversations** | Edit existing dialogues or write new ones. Pick moods, conditions, and actions from dropdowns, and switch between list view and a visual node tree. |
| **Voices and lip sync** (Ctrl+L) | Attach WAV, MP3, OGG, FLAC, or M4A voice files to dialogue lines. Lip sync is generated automatically in any language. |
| **Quests** (Ctrl+J) | Browse and edit all quests, journal entries, XP and money rewards, and every trigger that advances a stage. Create new quests and stages without scripting. |
| **Items** (Ctrl+E) | Edit weapons, armor, books, and other items through a readable form editor, or clone existing items with "New item like this…". |
| **Characters** (Shift+C) | Configure NPC names, factions/attitudes, weapons, dialogues, and shops. Edit shared stat templates (Ctrl+T) or create per-character stats. |
| **Custom models** (Ctrl+M) | Import FBX, OBJ, or glTF models from Blender or other 3D tools for props, weapons, items, and characters (including Mixamo, Unreal, Rigify, and VRoid rigs) with working facial animation. Export existing game assets with "Save for Blender…". |
| **Custom images** | Import PNG, JPG, TGA, or BMP files for world textures, inventory icons, posters, signs, and graffiti. |
| **Player outfits** (Ctrl+U) | Customize player models and first-person viewmodel hands per clan, gender, and armor tier. |
| **Merchants** (Ctrl+G) | Edit vendor inventories and story-progression unlocks, or turn any NPC into a merchant. |
| **Data files and scripts** | Edit clans, loot tables, difficulty, and other `vdata` files in structured forms, plus syntax-highlighted editing for Python scripts and material files. |
| **Search and replace** (Ctrl+F) | Search across all maps, dialogues, data files, and scripts at once, and bulk-rename references in your mod. |
| **Validation checks** | Catch broken map connections (Ctrl+K) and Python 2.1 script errors (Ctrl+Shift+K) before launching the game. |
| **Mod management** | Toggle mods, adjust load order, and inspect conflicts between mods. |
| **Play this map** (F5) | Launch the game directly into the active map and inspect **Log of the last game** for runtime errors. |
| **Mod Organizer** | Integrates with [Bloodlines Mod Organizer](https://github.com/bbnng/bloodlines-mod-organizer) b0.2+ to read, save, and launch mods directly from your BMO setup. |
| **AI assistants** | Optional [MCP integration](docs/MCP.md) for Claude and other MCP clients. Disabled unless you explicitly connect an assistant. |

Imported models and textures are watched on disk: re-export from Blender or overwrite an image file, and the editor
reimports it automatically.

### 3D viewport controls

Navigation matches Blender: middle-click drag to orbit, Shift + middle-click drag to pan, scroll wheel to zoom, and
right-click + `W A S D Q E` for fly mode. Press `G` to move and `R` to rotate the selection, tap `X`, `Y`, or `Z` to
lock an axis, and type a number for exact offsets or angles. The status bar at the bottom shows context-sensitive
shortcuts, and **Help > Keyboard and mouse** lists all bindings.

## Good to know

- **Existing saves cache visited maps.** To see map changes, launch via **Play** in the editor, load a save from before
  you visited that map, or run `map <name>` in the in-game console.
- **Map lighting is pre-baked.** Adding or moving a static `light` entity has no effect in-game; use `light_dynamic`
  instead.
- **Level geometry cannot be edited.** You can replace wall and floor textures and edit entities, but structural changes
  still require Hammer.
- **Custom model budgets:** Vanilla assets use a few thousand triangles, so keeping your models in a similar range is
  best for performance. Up to 100,000 triangles and 32 materials are supported.
- **Crash recovery:** Unsaved edits are backed up every 15 seconds and offered for recovery on the next launch.
- **Fault tolerance:** Broken or unreadable files in a mod are skipped with a warning instead of crashing the editor.

## Building from source

Requires [Rust](https://rustup.rs) 1.99 or newer and the Visual Studio C++ build tools with the Windows SDK.

```
cargo run --release -p bck-app
cargo test --workspace
```

Standard tests run without a game installation. Ignored tests require a game copy pointed to by `BCK_GAME` (some write
to that directory, so use a test copy rather than your main install).

| Path | Description |
|---|---|
| `crates/bck-vfs` | Virtual filesystem mirroring the game's load order (packs, patches, mods) |
| `crates/bck-formats` | Parsers and writers for `.bsp`, `.mdl`, `.tth`, `.vmt`, `.dlg`, `.fgd`, KeyValues, and BLSE map patches |
| `crates/bck-project` | Project state, undo/redo, mod saving, validation, and search |
| `crates/bck-import` | 3D model and image import pipelines |
| `crates/bck-viewport` | 3D viewport renderer |
| `crates/bck-voice` | Local phoneme alignment and lip-sync generation |
| `crates/bck-mcp` | Model Context Protocol server for AI assistants |
| `crates/bck-ui` | Editor UI built with [Rune](https://github.com/anomalyco/rune) |
| `crates/bck-app` | Application entry point |
| `tools/voice` | Training and evaluation scripts for the lip-sync model |
| `tools/icon.py` | Application icon generator |
| `tools/package_release.py` | Release archive packager (used by GitHub Actions) |

## AI disclosure

This project was written with the assistance of AI. Lip sync uses a small local recognition model that runs entirely on
your machine; audio files are never sent over the network.

## Credits

- [Rune](https://github.com/anomalyco/rune) for the UI framework, along with the authors of all third-party crates used.
- The CMU Pronouncing Dictionary, LibriSpeech, and its forced alignments used to train the lip-sync model; see
  [THIRD-PARTY.md](THIRD-PARTY.md).
- The Unofficial Patch team, Psycho-A and everyone behind the Bloodlines SDK, and Troika Games for the original game.
  This is a fan project and is not affiliated with Troika, Activision, or Paradox Interactive.

## License

Licensed under GPL-3.0-only with an attribution notice; see [LICENSE](LICENSE) and [NOTICE](NOTICE). Any mods you
create with this editor belong solely to you and are not subject to this license.
