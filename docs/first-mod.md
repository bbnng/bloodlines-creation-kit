# Your first mod: The Lost Watch

[← The guide](README.md)

You will make a small quest in the diner in Santa Monica. Walter has lost his father's watch. The player finds it, brings
it back, and gets a reward. On the way you learn how to add a person, a conversation, an item and a quest.

It takes about half an hour. After part 1 you already have something you can play.

![Walter in the game](images/game-talk.jpg)

You need the editor and BLSE installed. If they aren't, read [Getting started](getting-started.md) first.

## Part 1: Someone to talk to

### Open the map

1. On the start page, click **Start a mod…**, type `lost_watch`, and click **Make this mod**.
2. Click **Open a map**, type `diner`, and choose **Santa Monica (Surfside Diner)**.

There are two thugs in the picture. They belong to a later part of the story, and in the game you don't see them until
then. You will meet this in many maps, so don't worry about it.

### Add Walter

1. On the right, click **Add a character**.
2. Type `blueblood_male`, click the result, and click **Use this one**.

   ![Choosing what he looks like](images/choose-look.png)

3. He now stands somewhere near the door. Press **G**, move the mouse to a free place on the floor, and click. The middle
   of the room is good.
4. The player comes in through the door, so Walter should look at it. Press **R**, type `180`, and press Enter to turn
   him around.
5. On the right, change his **Name** to `walter`, and tick **Cannot be killed**. If he died, nobody could finish the
   quest.

![Walter in the diner](images/walter.jpg)

### Give him something to say

1. In the **Conversation** row on the right, click the folder, then **New conversation…**, then **Start writing**.
2. Your first line is ready. Type over it:

   > You there. You haven't seen a silver watch, have you? It was my father's.

3. Find **The player's replies** on the right and click the **+**. Type:

   > Where did you lose it?

4. Walter needs an answer to that. Click **Add a line for it** and type:

   > Right here, tonight. I only went to the counter and back.

5. Click the **+** at **The player's replies** and type `I'll look around.`
6. Click Walter's line "Right here, tonight…" in the list, click the **+** again, and type `Not my problem.`
7. Click Walter's first line, click the **+**, and type `No. Good luck.`

It should look like this. The white lines are Walter's. The grey ones under them are what the player can answer.

![The conversation](images/conversation.png)

**ends** means that the conversation is over after this reply.

### Try it

Press <kbd>Ctrl</kbd>+<kbd>S</kbd>, then click **Play**. The game starts in the diner. Walk up to Walter and talk to him.

That's a mod! Close the game before you go on.

## Part 2: The watch

### Make the item

New items always start as a copy of one that the game already has.

1. Open **Tools > Items**, type `watch` in the search, and click **Fancy Watch**.
2. Click **New item like this…**, type `Walter's Watch` as the **Name in the game**, and click **Create item**.
3. Change the **Description** to: `An old silver watch. On the back: "For Walter, from Dad".`
4. Take the tick away from **Can be dropped and sold**, so the player can't sell it by accident. Also take it away from
   **Several in one place**.

![The new item](images/item-watch.png)

### Put it into the map

1. Click the map's tab, **Santa Monica (Surfside Diner)**, to go back to the 3D view.
2. Fly to the counter: hold the right mouse button and use **W A S D**. Look down at the floor between two of the stools.
3. Click the **Walter's Watch** tab, then **Put into the map** on the right. The watch lies where you were looking.

![The watch on the floor](images/watch-in-map.jpg)

If it is in the wrong place, move it with **G**.

## Part 3: The quest

A quest is a list of stages. This one has three: looking for the watch, found it, gave it back.

1. Open **Tools > Quests** and click **New quest…**.
2. Type `The Lost Watch`, leave it on **Santa Monica**, and click **Make it**.
3. The first stage is there already. Click it, and type its text on the right, under **In the journal**:

   > Walter lost his father's watch in the Surfside Diner. He was only at the counter.

4. Click **Add a stage** and type:

   > You found the watch. Walter will be glad to have it back.

5. Click **Add a stage** again and type:

   > You gave Walter his watch back.

   For this last stage, click **Success**, and give 1 for **Experience points** and 50 for **Money**.

![The finished quest](images/quest.png)

In the picture you see under each stage what moves the quest there. Yours says "Nothing in the game moves the quest
here" for now. You change that next.

## Part 4: Put it all together

A quest never moves by itself. You have to say when.

### Stage 1: the player says he'll look around

1. Click the **walter.dlg** tab, then the reply "I'll look around."
2. On the right, under **What happens**, choose **Add… > Move a quest on**.
3. Click **Choose…** and pick **The Lost Watch**. Stage 1 is chosen already.

### Stage 2: the player finds the watch

1. Go to the map's tab and click the watch.
2. On the right, click the **+** next to **Connections**.
3. Under **When**, choose **When the player picks it up**.
4. Under **Only if**, choose **Add… > Quest**, and pick **The Lost Watch**. It says **is** stage 1, and that is right: the
   journal should only change if Walter has asked the player for help.
5. Under **What else happens**, choose **Add… > Move a quest on**. Pick **The Lost Watch**, then stage 2.
6. Click **Done**. "Tell this object" stays empty.

![The connection on the watch](images/connection.png)

### Stage 3: Walter gets it back

1. In **walter.dlg**, click **New line** and type:

   > That's it! My father's watch! Here, take this.

2. Click the **+** at **The player's replies** and type `Glad I could help.`
3. Under **What happens**, add two things:
   - **Take an item**: Walter's Watch
   - **Move a quest on**: The Lost Watch, stage 3

   ![What happens with this reply](images/reply-actions.png)

4. So far nothing leads to this new line. Click "That's it! My father's watch!…" in the list, then the **+** next to
   **Comes after**. This makes a rule: the conversation starts here *if* something is true.
5. Under **Only if**, choose **Add… > Has the item**, and pick **Walter's Watch**.

   ![The rule for how the conversation starts](images/start-rule.png)

Now Walter begins with this line whenever the player has the watch.

### Two more lines

Without these, Walter would ask about his watch again and again as if you had never met. You know all the steps already:

| New line | Reply | Rule: **Only if** |
|---|---|---|
| Any luck with my watch? | Still looking. | **Quest** The Lost Watch **is** stage 1 |
| It keeps perfect time. Thank you. | Take care, Walter. | **Quest** The Lost Watch **is** stage 3 |

Click **Tree** at the top to see the whole conversation as a picture:

![The conversation as a tree](images/conversation-tree.png)

On the left are the rules. The game checks them from top to bottom and starts with the first one that is true. If none
is, it starts with "You there."

## Part 5: Play it

1. Save with <kbd>Ctrl</kbd>+<kbd>S</kbd>. If the game is still running, close it: it reads quests only when it starts.
2. Click **Play**.
3. Talk to Walter, find the watch at the counter, and bring it back.

In the journal, the quest is now under **Completed**:

![The quest in the journal](images/game-journal.jpg)

Congratulations, you have made a real quest. If something didn't work, look at
[When something doesn't work](troubleshooting.md).

## What next?

- Give Walter a voice: [Voices](voices.md).
- Give the player a choice: a reply that keeps the watch, with a third way for the quest to end. See
  [Conversations](conversations.md) and [Quests](quests.md).
- Give the mod to a friend: [Sharing your mod](sharing.md).
