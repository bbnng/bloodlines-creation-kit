# Your own models

[← The guide](README.md)

You can bring in models from Blender, or from any other program that saves **FBX**, **OBJ** or **glTF** (`.glb`). The
textures come with them. They can be inside the file or lie next to it, as PNG, JPG, TGA or BMP.

You don't have to convert anything yourself, but you need the Unofficial Patch's SDK. See
[Getting started](getting-started.md#what-you-need).

## A thing for a map

1. Open the map and look at the place where it should go.
2. Choose **File > Import model…** (<kbd>Ctrl</kbd>+<kbd>M</kbd>), or drag the file into the window.
3. Check the size. The editor tells you how big it is next to a person.
4. Click **Import**.

![Importing a model](images/import-model.png)

- **Solid**: what people bump into. **Simple** is one shape around everything and is right for most things. **Each
  piece** is better for something you can walk under, like a table. For that, it must be made of separate pieces.
- **Made of**: how it sounds when something hits it.

## A weapon or another item

1. First make the item: [Items](items.md#make-a-new-one). Start from one that is held the same way.
2. Under **Looks**, click **Save for Blender…**. This gives you the old weapon as a file.
3. Open that file in Blender (**File > Import > glTF 2.0**). Put your own model in the **same place**, in the same
   direction and size. Then delete the old one. This way the hand will hold it in the right spot.
4. Export yours as glTF or FBX.
5. Back in the editor, click **Own model…** and choose your file.

![A new look for a weapon](images/new-weapon.png)

If it doesn't fit perfectly, use **Tip over**, **Spin** and the three numbers. **Show the old one** lets you compare.

The item then has the new look everywhere: in the hand, on the floor, in the inventory, and as the small picture.

## A character

The easiest way is to change somebody who is already in the game:

1. Select a person in a map and click **Save for Blender…** on the right.
2. Change them in Blender: clothes, hair, face, body. Keep the skeleton.
3. Export everything, **with the skeleton**.
4. Click **Own model…** and choose your file.
5. Choose whether only this person gets it (**As a new look**), or everyone who looked like the old one (**In place of the
   old one**).

The new body moves like the old one, and the face still talks.

You can also use a character with another skeleton, for example from **Mixamo**, **Unreal**, **Rigify** or **VRoid**. The
editor fits the joints onto the ones the game knows. Take a good look at the shoulders and hands afterwards.

For the player, do the same in **Tools > Player's outfits**.

## Change it again

Keep your file where it is. When you export it again from Blender, the editor notices and brings in the new version by
itself. <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>M</kbd> does it by hand.

## How detailed can it be?

The game is from 2004. Its characters have about 4,000 triangles, and most things have far fewer. Stay close to that and
everything runs well. Up to 100,000 triangles and 32 materials work, but use such models rarely.

**Only use models that you are allowed to use.** If you downloaded one, read its license before you share your mod.
