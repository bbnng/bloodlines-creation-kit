# Items and merchants

[← User Guide](README.md)

Open **Tools > Items** (<kbd>Ctrl</kbd>+<kbd>E</kbd>) to browse and edit every inventory item in the game: weapons,
armor, books, keys, and miscellaneous items.

![The Katana](images/item-katana.png)

## Editing an item

Select any item to modify its display name, description, price, damage, or stats. Changes apply globally wherever that
item is used.

For weapons, the calculated damage readout below the attack stats shows effective damage at a given skill level so you
can balance weapons easily. The right-hand panel also lists every merchant that stocks the item and every map where it
is placed.

## Creating a new item

1. Find an existing item of the **same type and grip** (clone a sword for a new sword, a pistol for a new pistol, etc.).
2. Click **New item like this…**, enter a name, and click **Create item**.
3. Adjust its properties as needed.

The new item inherits the animations and behavior of the base item. To swap out its 3D model, see
[Your own models](models.md#weapons-and-items).

> Save files that contain a custom item depend on your mod from that point on; loading that save without the mod
> installed will crash the game. Make sure to note this in your mod description.

## Item effects

Items can grant bonuses either **while equipped/held** or passively **while carried in the inventory**. Click **Add an
effect…** to pick a modifier (Strength, Hacking, XP gain, etc.). For armor, the key effect is **Protection**, ranging
from `0` to `5`.

## Getting the item to the player

- **Put into the map:** Places the item at the center of the active 3D viewport.
- **Sell it…:** Adds the item to a merchant's inventory.
- **Dialogue:** Grant it through a reply using What happens > **Give an item**.

To test an item quickly in-game, open the console and run `give <item_class>`. The exact console command is shown in the
bottom-right corner of the item editor.

## Merchants

Open **Tools > Merchants** (<kbd>Ctrl</kbd>+<kbd>G</kbd>) to inspect and edit vendor inventories.

![What Trip sells](images/merchant.png)

- Click **Add goods…** to stock an item, or click the trash icon to remove one.
- The dropdown beside each item sets when it unlocks based on story progression (for example, "After the Elizabeth
  Dane").
- Prices are controlled on the item itself rather than in the merchant list. A new character pays 1.8x the base price,
  scaling down as their Haggle skill increases.

### Turning an NPC into a merchant

1. Select the NPC in a map and make sure they have a **Name**.
2. Click **Make a merchant** in the right-hand panel and add items to their stock.
3. In their dialogue, add a reply with What happens > **Open their shop**.
