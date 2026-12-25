# Your own models

[← User Guide](README.md)

You can import 3D models from Blender or any tool that exports **FBX**, **OBJ**, or **glTF** (`.glb`). Embedded
textures and companion image files (PNG, JPG, TGA, or BMP) are imported alongside the mesh automatically.

No manual Source-format conversion is required, though you do need the **Bloodlines SDK** installed. See
[Getting started](getting-started.md#what-you-need).

## Map props

1. Open a map and point the viewport where the prop should go.
2. Choose **File > Import model…** (<kbd>Ctrl</kbd>+<kbd>M</kbd>), or drag the model file straight into the window.
3. Check the scale readout comparing your model against a standard human height.
4. Click **Import**.

![Importing a model](images/import-model.png)

- **Collision:** Collision mesh mode. **Simple** wraps the prop in a single convex hull (best for most props). **Per
  mesh** builds separate hulls per sub-mesh, which is useful for objects the player can walk under or through (like a
  table or archway), provided the model is split into separate meshes.
- **Surface material:** Surface material used for impact and footstep sounds.

## Weapons and items

1. Create the item first by cloning a weapon or item with the same grip: [Items](items.md#creating-a-new-item).
2. Under **Models & icon**, click **Export for Blender…** to export the vanilla item as a reference `.glb`.
3. Import that file in Blender (**File > Import > glTF 2.0**), align your custom model to the exact same position,
   orientation, and scale, then delete the reference mesh. Matching the reference ensures the character's hand grips it
   correctly.
4. Export your model as glTF or FBX.
5. Back in the editor, click **Import model…** and select your exported file.

![A new look for a weapon](images/new-weapon.png)

If the alignment needs fine-tuning, adjust **Flip 90°**, **Roll 90°**, and the position offsets. Toggle **Show reference
model** to compare directly against the original mesh.

The new model is automatically applied everywhere: in-hand, world/ground model, inventory view, and the generated
inventory icon.

## Characters

The most reliable workflow is to modify an existing game character:

1. Select an NPC in a map and click **Export for Blender…** in the right-hand panel.
2. Edit the mesh in Blender (clothing, hair, face, proportions) while keeping the original skeleton intact.
3. Export the full scene **including the armature/skeleton**.
4. Back in the editor, click **Import model…** and select your file.
5. Choose whether to apply it only to this NPC (**New model**) or replace that character model globally (**Replace
   globally**).

The imported character inherits the original animations and keeps working facial animation and lip sync.

You can also import characters rigged to other skeletons, including **Mixamo**, **Unreal**, **Rigify**, and **VRoid**.
The editor retargets the joints onto Bloodlines' skeleton automatically; inspect the shoulders and hands afterward to
make sure the proportions map cleanly.

To replace a player model, follow the same steps inside **Tools > Player outfits**.

## Live reimport

Keep your exported file in the same path. Whenever you re-export from Blender, the editor detects the update and
reimports the model automatically. You can also trigger a manual reload with
<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>M</kbd>.

## Polygon budgets and licensing

Bloodlines runs on a 2004 engine: vanilla characters sit around 4,000 triangles, and most props use far fewer. Keeping
your assets close to that range ensures smooth performance. The importer supports up to 100,000 triangles and 32
materials, but reserve high-poly meshes for occasional hero assets.

**Only bundle models you have the rights to redistribute.** Check the license of any third-party asset before publishing
your mod.
