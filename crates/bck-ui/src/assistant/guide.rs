//! What an assistant has to know about the game and the editor.

use bck_mcp::Prompt;

pub const GUIDE: &str = "bloodlines://guide";

/// Comes with the first message, so it is short.
pub const SHORT: &str = "\
The Bloodlines Creation Kit edits Vampire: The Masquerade - Bloodlines: maps, conversations, items, quests, scripts. \
You work in the same editor as the user: they see each change at once, and each of your calls is one step they can undo.

- Start with get_status. Saves go into one mod folder (choose_mod); the game's own files never change. If no mod is chosen, ask the user for a name.
- Changes exist only in the editor until save. Save when a piece of work is complete, not after every call.
- Look before you place: find_objects, take_picture, measure_space. Look again afterwards, and use check_map.
- describe_class tells what an object can do. Do not guess properties, outputs or inputs.
- See how the game does it: search_game finds every use of a name, item, quest or variable; copy what works.
- 1 unit is about an inch, Z is up, yaw 0 looks along +X and 90 along +Y. Characters stand on their `at` point.
- Walls and floors cannot be changed, and baked light neither (use light_dynamic).
- Never start the game (play_map) unless the user wants it.

The resource bloodlines://guide explains conversations, quests, items and scripts in more detail.";

pub const LONG: &str = include_str!("guide.md");

pub fn prompts() -> Vec<Prompt> {
    vec![
        Prompt {
            name: "new_character",
            title: "Put a new character in the world",
            about: "Places a character with a conversation of their own",
            arguments: &[("who", "Who they are and what they want"), ("where", "The place, like Santa Monica in front of the clinic")],
            text: "Put a new character into the game with the Bloodlines Creation Kit.\n\nWho: {who}\nWhere: {where}\n\nRead bloodlines://guide first. Find the place in the map and take pictures of it. Look at how a similar character of that map is set up (read_objects) and at their conversation, and do it the same way: model, animations, conversation. Show me the place and the text of the conversation before you save.",
        },
        Prompt {
            name: "new_conversation",
            title: "Write a conversation",
            about: "Adds a new branch to a character's conversation",
            arguments: &[("character", "Who speaks"), ("about", "What it is about and how it can end")],
            text: "Add to the conversation of {character}: {about}\n\nRead bloodlines://guide first, then the existing conversation (list_files, read_dialogue). Keep to how the character talks. Offer replies that fit different sorts of player characters, some with conditions, as the game does. Show me the text before you save.",
        },
        Prompt {
            name: "check_my_mod",
            title: "Check my mod",
            about: "Looks for everything that could go wrong with the chosen mod",
            arguments: &[],
            text: "Check the mod I am working on with the Bloodlines Creation Kit, without changing anything: get_status, list_files with of_mod, check_conflicts, check_scripts, read_game_log with problems, and for each map it changes open_map and check_map. For each conversation it changes, look at the problems read_dialogue gives. Then tell me in plain words what is wrong, the worst first, and what you would do about it.",
        },
        Prompt {
            name: "explain_map",
            title: "Explain a map",
            about: "Tells what is in a map and how its events hang together",
            arguments: &[("map", "The map, like sm_pawnshop_1")],
            text: "Open {map} in the Bloodlines Creation Kit and explain it to me, without changing anything: where it is, who and what is there, and how its events work - triggers, doors, scripts, and which quests and conversations they belong to. Use pictures to see it, and read_objects for the connections.",
        },
    ]
}
