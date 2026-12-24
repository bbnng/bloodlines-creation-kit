# Items and merchants

[← The guide](README.md)

Open **Tools > Items** (<kbd>Ctrl</kbd>+<kbd>E</kbd>). Everything that fits into a pocket is here: weapons, armor, books,
keys, and the rest.

![The Katana](images/item-katana.png)

## Change an item

Click it, and change the name, the description, the price, the damage or anything else. It changes for the whole game.

For weapons, the line under the attack tells you how much damage it does with a certain skill, so you can compare.

On the right you see who sells the item and where in the game it is.

## Make a new one

1. Find an item that is **used in the same way**. For a new sword, take a sword. For a new pistol, take a pistol.
2. Click **New item like this…**, give it a name, and click **Create item**.
3. Change it as you like.

The new item is held and used like the old one. To give it its own look, see [Your own models](models.md).

> A saved game that has your new item in it needs your mod from then on. Without the mod, the game crashes when it loads
> that save. Tell the people who use your mod.

## Effects

An item can do something for the player **while it is worn or in hand**, or already **while it is carried**. Choose **Add
an effect…** and pick one: more strength, better hacking, more experience, and so on. For armor, the most important one is
**Protection**, from 0 to 5.

## How the player gets it

- **Put into the map**: it lies where the middle of the 3D view points.
- **Sell it…**: a merchant has it.
- **In a conversation**: What happens > **Give an item**.

To try an item quickly, type `give` and its name for scripts in the game's console. The editor shows the whole command at
the bottom right.

## Merchants

Open **Tools > Merchants** (<kbd>Ctrl</kbd>+<kbd>G</kbd>) to see what each one sells.

![What Trip sells](images/merchant.png)

- **Add goods…** puts something new in the shop. The trash can takes something out.
- The list next to each thing says **from when on** the merchant has it. The game goes by the story, for example "After
  the Elizabeth Dane".
- You set the price on the item itself, not here. A new character pays 1.8 times that price. With better Haggle, it gets
  cheaper.

### Make someone a merchant

1. Select the character in the map and give them a **name**.
2. Click **Make a merchant** on the right, and add the goods.
3. Go to their conversation, and give a reply What happens > **Open their shop**.
