# Sharing your mod

[← The guide](README.md)

Your mod is one folder. To give it to somebody, you give them that folder.

## Before you share it

- [ ] Everything is saved.
- [ ] **Tools > Check map** and **Tools > Check scripts** find nothing in your mod.
- [ ] You have played it from start to finish, best with a **new game** or a save from before the maps you changed.
- [ ] You have the right to share everything in it: models, pictures, recordings, and voices.

## Give it a name and a version

Choose **Tools > Show the mod's folder** and open `mod.ini` with Notepad. It looks like this. Lines you don't have yet can
be added:

```
[mod]
name = The Lost Watch
version = 1.0
author = Your name
description = A small quest in the Surfside Diner.
```

## Make the zip

1. In the window that **Tools > Show the mod's folder** opened, go up one folder. Now you see your mod's folder itself.
2. Right-click it and choose **Compress to ZIP file** (Windows 11), or **Send to > Compressed (zipped) folder**
   (Windows 10).

When you open the zip, there should be one folder with your mod's name, and `mod.ini` should be inside it.

You can upload it to [Nexus Mods](https://www.nexusmods.com/vampirebloodlines), for example.

## What to tell people

Copy this and change what you need:

> **Requirements:** the Unofficial Patch, and the newest
> [Bloodlines Script Extender (BLSE)](https://github.com/bbnng/bloodlines-script-extender/releases).
>
> **Install:** extract the zip into `Bin\loader\blse\mods` in the game's folder. With Bloodlines Mod Organizer, install
> the zip there.
>
> **Remove:** delete the mod's folder.
>
> Start a new game, or load a save from before you first visited the maps of this mod. If your save has new items from
> this mod in it, keep the mod installed. Otherwise the save won't load.

## Working with other mods

Two mods can change the same map, the same conversation, and even the same item. The game puts them together. Only when
both change **exactly the same thing**, for example the price of the katana, one of them has to win.

The order in **Tools > Mods…** decides: the lower one wins.

**Tools > Conflicts between mods** shows you what your mods take from each other.

Three things help you to get along with other mods:

- Change only what you need.
- Put your mod's name in front of the names you make up.
- Don't change the game's big script files if you can avoid it. They are replaced as a whole. See
  [Scripts](scripts.md#scripts).

## Updating your mod

- Raise the version in `mod.ini`.
- Don't rename items or quests that people may already have in their saves.
- Don't take an item out of the mod. A save that has it would no longer load.
