# Bloodlines Creation Kit

> **This program is in alpha.** It has been tested a lot, also in the real game, but expect bugs, and some things will
> still change. Keep a copy of the mods you make with it, and please
> [report](https://github.com/bbnng/bloodlines-creation-kit/issues) what goes wrong.

An editor for *Vampire: The Masquerade – Bloodlines*, in the spirit of Skyrim's Creation Kit. Look at the game's
maps in 3D, move things around, write conversations and quests, make items and characters, and try it all in the
game. No programming needed.

**It never changes the game's own files.** Everything you make goes into one mod folder of the
[Bloodlines Script Extender](https://github.com/bbnng/bloodlines-script-extender) (BLSE),
`Bin\loader\blse\mods\<your mod>`. Switch that mod off and the game is as it was. Most changes are saved as a few
lines that say what is different, so several mods can change the same map or file.

## Requirements

- Windows 10 or 11, 64-bit, and a graphics card with DirectX 12.
- *Vampire: The Masquerade – Bloodlines* with the **Unofficial Patch**.
- The **Bloodlines SDK** by Psycho-A, a free download from [ModDB](https://www.moddb.com/mods/vtmb-unofficial-patch/downloads/bloodlines-sdk)
  or [Planet Vampire](https://planetvampire.freeforums.net/thread/219/bloodlines-sdk): copy its folder
  `SDKBinaries` into the game folder. It gives the editor the descriptions of all objects, and is needed for your own
  models.
- [BLSE](https://github.com/bbnng/bloodlines-script-extender/releases), the newest version. The editor also opens
  without it, but the game needs it to play what you make.

## Installing

Download the zip from the [releases page](https://github.com/bbnng/bloodlines-creation-kit/releases), extract it
wherever you like and start `bck-app.exe`. The editor finds the game by itself; otherwise use **File > Choose game
folder**. To remove it, delete its folder; your settings are in `%LOCALAPPDATA%\BloodlinesCreationKit`.

## The guide

**[Read the guide](docs/README.md)**: how to install and use the editor, a
[first mod step by step](docs/first-mod.md) with pictures, a page for everything you can make, how to share your mod,
and what to do when something doesn't work. It is also in the download, and under **Help > Guide** in the editor.

## Your first change

1. **Start a mod…** on the start page, and give it a name.
2. Open a map, for example *Santa Monica (Hub)*.
3. **Edit > Add character…**: pick a look, and somebody new stands in the map. On the right you say in plain words
   who they are and what they say.
4. **Save**, then **Play**. The game starts right in that map.

## What you can do

| | |
|---|---|
| **Maps** | Every map with its light, props, characters and decals. Move, turn, copy, delete and add objects, and connect them ("when this door opens, start that sound, but only if the player has the key"). |
| **Conversations** | Change what characters say and what the player can answer, or start new ones. Choose the mood, what happens and when a reply is there from lists. See it as a list or as a tree. |
| **Voices and lip sync** (Ctrl+L) | Give a line a recording: WAV, MP3, OGG, FLAC or M4A. The mouth moves to it by itself, in any language. |
| **Quests** (Ctrl+J) | All quests with their journal texts, experience and money, and everything that moves them on, one click away. New quests and stages too. |
| **Items** (Ctrl+E) | Weapons, armor, books and everything else as a form in plain words. "New item like this…" makes your own. |
| **Characters** (Shift+C) | Name, attitude to the player, weapons, conversation, shop. Health, strength and skills are stats that many can share (Ctrl+T), or that one has alone. |
| **Your own models** (Ctrl+M) | From Blender or any program that writes FBX, OBJ or glTF: for maps, for weapons and items, and for characters, also from a Mixamo, Unreal, Rigify or VRoid skeleton. The face goes on talking. "Save for Blender…" goes the other way. |
| **Your own pictures** | PNG, JPG, TGA and BMP: textures, item pictures, posters, signs and graffiti. |
| **Player's outfits** (Ctrl+U) | What the player looks like for each clan, sex and armor, with the first-person hands. |
| **Merchants** (Ctrl+G) | What each one sells, and from which point of the story on. Any character can become one. |
| **Data files and scripts** | Clans, loot, difficulty and the rest as forms; Python, materials and other text files with colors. |
| **Search and replace** (Ctrl+F) | Every map, conversation, data file and script at once. |
| **Checks** | Mistakes in maps (Ctrl+K) and scripts (Ctrl+Shift+K), found before the game is started and said in plain words. |
| **Mods** | Their order, which are on, and what they take from each other. |
| **Play this map** (F5) | Starts the game right in the open map. **Log of the last game** shows what went wrong in it. |
| **Mod Organizer** | With [Bloodlines Mod Organizer](https://github.com/bbnng/bloodlines-mod-organizer) b0.2 or newer the editor reads your mods there, saves into them, and starts the game from there. |
| **AI assistants** | Claude and others can work in the open editor if you connect them: [docs/MCP.md](docs/MCP.md). Nothing is connected unless you do it. |

What you import follows its file: export again in Blender or save the picture, and the editor brings it in anew.

### Getting around in 3D

As in Blender: middle button turns, Shift + middle button slides, the wheel zooms, right button with W A S D Q E
flies. `G` moves and `R` turns the selection, `X` `Y` `Z` keep it on one axis, and a typed number is the exact
distance. The line at the bottom shows the keys that help right now; **Help > Keyboard and mouse** lists everything.

## Good to know

- **Saved games keep the old state of a map** they have already visited. Start the map fresh to see changes: Play in
  the editor, or `map <name>` in the console.
- **Light is baked into the maps.** A new or moved `light` does nothing in the game; use `light_dynamic`.
- **Walls and floors cannot be changed**, only their textures and what stands in a map.
- **Own models**: the game's have a few thousand triangles, and that is best for yours. Up to 100,000 and 32
  materials work.
- **Unsaved work survives a crash**: the editor notes it every 15 seconds and offers it at the next start.
- **A broken mod does not stop the editor**: files that cannot be read are left out, and it says which.

## Building

Needs [Rust](https://rustup.rs) 1.99 or newer and Visual Studio's C++ tools with the Windows SDK.

```
cargo run --release -p bck-app
cargo test --workspace
```

The tests need no game. Those marked as ignored do: they read its folder from `BCK_GAME`, and some write into it, so
give them a copy.

| Path | What |
|---|---|
| `crates/bck-vfs` | The game's files in the order the game sees them: packs, patch, mods |
| `crates/bck-formats` | Reading and writing `.bsp`, `.mdl`, `.tth`, `.vmt`, `.dlg`, `.fgd`, KeyValues, BLSE's map patches |
| `crates/bck-project` | The open map with undo, saving into mods, checking, searching |
| `crates/bck-import` | Models and pictures from other programs |
| `crates/bck-viewport` | The 3D view |
| `crates/bck-voice` | Hears which sound is where in a recording, for lip sync |
| `crates/bck-mcp` | The Model Context Protocol, for AI assistants |
| `crates/bck-ui` | The window, made with [Rune](https://github.com/anomalyco/rune) |
| `crates/bck-app` | The program |
| `tools/voice` | How the lip sync was taught |
| `tools/icon.py` | Draws the icon |
| `tools/package_release.py` | Makes the release zip (used by the GitHub workflow) |

## AI disclosure

The code was written with the help of AI. The lip sync uses a small recogniser of its own that runs on your
computer; no recording is sent anywhere.

## Credits

- [Rune](https://github.com/anomalyco/rune) for the window, and the authors of all other libraries in it.
- The CMU Pronouncing Dictionary, LibriSpeech and its alignments, from which the lip sync was taught; see
  [THIRD-PARTY.md](THIRD-PARTY.md).
- The Unofficial Patch team, Psycho-A and everybody behind the Bloodlines SDK, and Troika Games for the game. This is a fan project and is not
  affiliated with Troika, Activision or Paradox Interactive.

## License

GPL-3.0-only, with an attribution term; see [LICENSE](LICENSE) and [NOTICE](NOTICE). The mods you make with it are
yours: none of these terms apply to them.
