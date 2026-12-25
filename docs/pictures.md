# Your own pictures

[← User Guide](README.md)

The editor accepts PNG, JPG, TGA, and BMP image files.

## Posters, signs, and graffiti

1. Open a map and point the viewport directly at the target wall.
2. Choose **File > Import poster…**, or drag an image file straight into the viewport.
3. Set the desired width in centimeters.
4. Click **Import**.

![A new poster](images/poster.png)

The decal spawns where the center of the viewport is aimed and can be repositioned like any other entity. Transparent
areas in a PNG let the underlying wall show through, which makes PNG ideal for graffiti and decals.

## Replacing game textures

Textures cover walls, floors, props, and character models.

1. Open the **Files** tab on the left and search for the texture by name.
2. Select it and click **Export PNG…** on the right.
3. Edit the exported PNG in any image editor.
4. Click **Replace texture…** and select your edited file.

Replacing a texture updates it **everywhere** in the game that material is used. Higher-resolution images are scaled to
the same in-game surface area, so they simply render sharper.

Click **Revert to vanilla** to remove your override and restore the vanilla texture.

## Item icons

Every inventory item has a small icon shown in menus and merchant lists. Open the item in **Tools > Items**, locate
**Inventory icon** under **Models & icon**, and choose your image. If you give the item a
[custom 3D model](models.md#weapons-and-items), the editor renders a matching icon automatically.

## Live reimport

Overwrite the image file on disk from your image editor, and Bloodlines Creation Kit detects the change and reloads it
automatically.
