# Your first mod: The Lost Watch

[← User Guide](README.md)

In this walkthrough you will build a short quest set in Santa Monica's Surfside Diner: Walter has lost his father's
watch, and the player can track it down and return it for a reward. Along the way you will add an NPC, write a
conversation, create a custom item, and wire up a multi-stage quest.

Plan on about 30 minutes. By the end of Part 1 you will already have a working mod you can test in-game.

![Walter in the game](images/game-talk.jpg)

Make sure both the editor and BLSE are installed before starting; see [Getting started](getting-started.md) if you
haven't set them up yet.

## Part 1: Adding an NPC

### Open the map

1. On the start page, click **Start a mod…**, enter `lost_watch`, and click **Make this mod**.
2. Click **Open a map**, search for `diner`, and open **Santa Monica (Surfside Diner)**.

You will see two thugs standing in the diner in the editor. They belong to a later story event and stay hidden in-game
until then. Many Bloodlines maps contain dormant entities like this, so you can safely ignore them.

### Place Walter

1. In the right-hand panel, click **Add a character**.
2. Search for `blueblood_male`, select it, and click **Use this one**.

   ![Choosing what he looks like](images/choose-look.png)

3. Walter spawns near the entrance. Press **G**, move the cursor to an open spot on the floor near the middle of the
   room, and click to place him.
4. Rotate him to face the door: press **R**, type `180`, and press Enter.
5. In the inspector on the right, set his **Name** to `walter` and check **Cannot be killed** so the quest cannot be
   broken by his death.

![Walter in the diner](images/walter.jpg)

### Write his dialogue

1. In the **Conversation** row on the right, click the folder icon, select **New conversation…**, and click **Start
   writing**.
2. Replace the placeholder text in the first line with:

   > You there. You haven't seen a silver watch, have you? It was my father's.

3. Under **The player's replies** on the right, click **+** and enter:

   > Where did you lose it?

4. Click **Add a line for it** to write Walter's response:

   > Right here, tonight. I only went to the counter and back.

5. Click **+** under **The player's replies** and enter `I'll look around.`
6. Select Walter's "Right here, tonight…" line in the list, click **+** again, and add `Not my problem.`
7. Select Walter's opening line, click **+**, and add `No. Good luck.`

Your dialogue list should now match the screenshot below. White rows are Walter's lines; grey rows indented beneath them
are player replies.

![The conversation](images/conversation.png)

**ends** indicates that picking that reply closes the conversation.

### Test it in-game

Press <kbd>Ctrl</kbd>+<kbd>S</kbd> and click **Play**. The game launches directly into the diner. Walk up to Walter and
talk to him.

Close the game once you have verified it works, then continue to Part 2.

## Part 2: Creating the watch

### Create the item

New items are created by cloning an existing item of the same type.

1. Open **Tools > Items**, search for `watch`, and select **Fancy Watch**.
2. Click **New item like this…**, enter `Walter's Watch` for **Name in the game**, and click **Create item**.
3. Set the **Description** to: `An old silver watch. On the back: "For Walter, from Dad".`
4. Uncheck **Can be dropped and sold** so the player cannot accidentally lose or vendor the quest item, and uncheck
   **Several in one place**.

![The new item](images/item-watch.png)

### Place it in the diner

1. Switch back to the **Santa Monica (Surfside Diner)** tab.
2. Fly over to the counter (hold right-click and use **W A S D**) and aim the camera at the floor between two stools.
3. Switch to the **Walter's Watch** tab and click **Put into the map** on the right. The watch spawns where your camera
   was aimed.

![The watch on the floor](images/watch-in-map.jpg)

If it needs repositioning, select it and press **G**.

## Part 3: Setting up the quest

Quests are broken into stages. Here we need three: looking for the watch, finding it, and returning it.

1. Open **Tools > Quests** and click **New quest…**.
2. Name it `The Lost Watch`, keep the hub set to **Santa Monica**, and click **Make it**.
3. Select the first stage and enter its journal text under **In the journal**:

   > Walter lost his father's watch in the Surfside Diner. He was only at the counter.

4. Click **Add a stage** and enter:

   > You found the watch. Walter will be glad to have it back.

5. Click **Add a stage** once more and enter:

   > You gave Walter his watch back.

   For this final stage, select **Success**, set **Experience points** to `1`, and set **Money** to `50`.

![The finished quest](images/quest.png)

Each stage lists everything in the game that triggers it. Right now they all say "Nothing in the game moves the quest
here", which we will wire up next.

## Part 4: Connecting everything

Quests never advance automatically; you have to trigger each stage from a dialogue reply or a map connection.

### Stage 1: Accepting the quest

1. Open the **walter.dlg** tab and select the player reply `I'll look around.`
2. Under **What happens** on the right, choose **Add… > Move a quest on**.
3. Click **Choose…** and select **The Lost Watch** (stage 1 is selected by default).

### Stage 2: Finding the watch

1. Switch to the diner map tab and select the watch on the floor.
2. Click **+** next to **Connections** in the right-hand panel.
3. Under **When**, choose **When the player picks it up**.
4. Under **Only if**, choose **Add… > Quest** and select **The Lost Watch** (leaving it set to **is** stage 1, so the
   journal only updates if Walter has already asked for help).
5. Under **What else happens**, choose **Add… > Move a quest on**, pick **The Lost Watch**, and set it to stage 2.
6. Click **Done**. Leave **Tell this object** blank.

![The connection on the watch](images/connection.png)

### Stage 3: Returning the watch

1. In **walter.dlg**, click **New line** and enter:

   > That's it! My father's watch! Here, take this.

2. Click **+** under **The player's replies** and add `Glad I could help.`
3. Under **What happens**, add two actions:
   - **Take an item**: Walter's Watch
   - **Move a quest on**: The Lost Watch, stage 3

   ![What happens with this reply](images/reply-actions.png)

4. Right now nothing leads to this line. Select "That's it! My father's watch!…" in the list and click **+** next to
   **Comes after** to add a start condition.
5. Under **Only if**, choose **Add… > Has the item** and pick **Walter's Watch**.

   ![The rule for how the conversation starts](images/start-rule.png)

Walter will now open with this line whenever the player is carrying his watch.

### Follow-up lines

Without a couple of extra start rules, Walter would keep repeating his first line every time you talk to him. Add two
more lines using the same steps:

| New line | Reply | Start rule (**Only if**) |
|---|---|---|
| Any luck with my watch? | Still looking. | **Quest** The Lost Watch **is** stage 1 |
| It keeps perfect time. Thank you. | Take care, Walter. | **Quest** The Lost Watch **is** stage 3 |

Switch to **Tree** view at the top to see the full conversation flow:

![The conversation as a tree](images/conversation-tree.png)

Start rules appear on the left. When the player talks to Walter, the game checks them from top to bottom and uses the
first one whose condition passes. If none match, it falls back to "You there."

## Part 5: Final playthrough

1. Press <kbd>Ctrl</kbd>+<kbd>S</kbd> to save. If the game is still open from earlier, close it first since quests are
   only loaded on startup.
2. Click **Play**.
3. Talk to Walter, pick up the watch by the counter, and hand it back.

Open your quest log in-game and you should see the quest listed under **Completed**:

![The quest in the journal](images/game-journal.jpg)

If anything did not trigger as expected, check [Troubleshooting](troubleshooting.md).

## Next steps

- Add voice acting and lip sync for Walter: [Voices](voices.md).
- Branch the quest by adding a reply that lets the player keep the watch for an alternate ending:
  [Conversations](conversations.md) and [Quests](quests.md).
- Package your mod for other players: [Sharing your mod](sharing.md).
