# Quests

[← The guide](README.md)

Open **Tools > Quests** (<kbd>Ctrl</kbd>+<kbd>J</kbd>). On the left are all quests of the game, sorted by the part of the
journal they are in. In the middle are the stages of the quest you clicked.

![A quest](images/quest.png)

## Stages

A quest is a list of stages. Each one has:

- the text that the player reads **in the journal**
- whether the quest **goes on**, or ends with **success** or **failure**
- **experience points** and **money** that the player gets when the quest comes here

The reward comes automatically. Don't give the money again in the conversation.

A quest doesn't have to go through the stages in order. For a quest with two endings, make one stage for each ending and
move the quest to the right one. There can be 20 stages at most.

## Moving a quest on

A quest never moves by itself. Something has to move it:

- **a reply in a conversation**: What happens > **Move a quest on**
- **something in a map**: a [connection](maps.md#connections-when-this-happens-do-that) with What else happens >
  **Move a quest on**

Under each stage you see what moves the quest there. Click it to go to that place. If it says "Nothing in the game moves
the quest here", the player can never reach this stage.

This is also the best way to find out how a quest of the game works: open it, and click through the places.

## Asking about a quest

In conversations and connections, use **Only if > Quest**. Before the quest has begun, it is at **stage 0**.

A good habit: give the reply that starts your quest the condition "Quest is stage 0". Then the player can't start it
twice.

## Good to know

- The game reads quests only when it starts. After you change one, start the game again.
- A saved game remembers at which stage each quest is.
- There are four parts in the journal: Santa Monica, Downtown, Hollywood and Chinatown.
- Test all endings. **Play** takes you right into the map each time, with nothing done yet.
