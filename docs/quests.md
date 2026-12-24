# Quests

[← User Guide](README.md)

Open **Tools > Quests** (<kbd>Ctrl</kbd>+<kbd>J</kbd>). The left panel lists every quest grouped by journal hub, and the
center panel shows the stages for the selected quest.

![A quest](images/quest.png)

## Quest stages

Each quest consists of up to 20 stages. Every stage defines:

- **In the journal:** The log entry displayed to the player.
- **Outcome:** Whether the quest continues, or completes as a **Success** or **Failure**.
- **Rewards:** Optional **Experience points** and **Money** granted upon reaching this stage.

Stage rewards are awarded automatically by the engine, so don't also grant the same money or XP in the dialogue action
that triggers the stage.

Stages do not have to run sequentially. For branching quests with multiple endings, create a separate stage for each
outcome and jump directly to whichever stage matches the player's choice.

## Advancing a quest

Quests never progress on their own; something has to set each stage:

- **Dialogue replies:** What happens > **Move a quest on**
- **Map entities:** A [connection](maps.md#connections) with What else happens > **Move a quest on**

Beneath each stage, the editor lists every dialogue, map entity, and script that sets it. Click any entry to jump
directly to that reference. If a stage reads "Nothing in the game moves the quest here", it is currently unreachable.

This cross-reference view is also a great way to study how vanilla Bloodlines quests are structured.

## Checking quest state

In dialogues and connections, use **Only if > Quest** to branch on the current stage. Before a quest has started, its
stage is `0`.

As a rule of thumb, add `Quest is stage 0` to the dialogue reply that starts your quest so the player cannot accept it
more than once.

## Good to know

- Quest definitions are loaded only when the game starts. Restart the game after editing quests.
- Save files store each quest's current stage by title.
- The journal has four hub sections: Santa Monica, Downtown, Hollywood, and Chinatown.
- Test every branch and ending. **Play** launches straight into the active map with a fresh state each time.
