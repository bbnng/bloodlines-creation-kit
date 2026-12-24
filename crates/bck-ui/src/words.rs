//! Plain words for the game's own names of things: what a class is, when an output happens.

/// What people put into maps, the most wanted first: class, name, what it is good for.
pub const COMMON: [(&str, &str, &str); 30] = [
    ("prop_dynamic", "Object", "Stands where you put it: furniture, machines, statues."),
    ("prop_physics", "Loose object", "Has weight: it falls, and the player can push it."),
    ("prop_destructable", "Breakable object", "Falls apart when it is hit."),
    ("item_container", "Container", "Holds items the player can take."),
    ("item_container_animated", "Container that opens", "Like a container, with a lid or a door that moves."),
    ("item_container_lock", "Lock for a container", "Keeps a container shut until it is picked or a key is used."),
    ("prop_doorknob", "Door handle", "Lets the player open a door, or pick its lock."),
    ("prop_doorknob_electronic", "Electronic door handle", "Opens a door with a card, or from a computer."),
    ("prop_keypad", "Code lock", "The player types a code to open something."),
    ("prop_switch", "Switch", "The player flips it, and something happens."),
    ("prop_button", "Button", "The player presses it, and something happens."),
    ("prop_hacking", "Computer", "The player can read and hack it."),
    ("prop_sign", "Note or sign", "The player reads a text on it."),
    ("inspection_node", "Thing to look at", "Shows a short text when the player looks closely."),
    ("light_dynamic", "Light", "Shines right away, and can move and change its color."),
    ("env_sprite", "Glow", "The shine around a lamp."),
    ("point_spotlight", "Beam of light", "A visible cone of light."),
    ("env_particle", "Smoke, fire, sparks", "Plays one of the game's particle effects."),
    ("point_explosion", "Explosion", "Goes off when it is told to."),
    ("ambient_generic", "Sound", "Plays a sound file from this place."),
    ("ambient_soundscheme", "Sound of an area", "The background noises and music around the player."),
    ("infodecal", "Picture on a wall", "Posters, stains and graffiti."),
    ("npc_maker", "Spawner of characters", "Brings new characters into the map while the game runs."),
    ("intersting_place", "Place where people stop", "Passers-by go there and do something: smoke, lean, use a phone."),
    ("point_teleport", "Teleport", "Moves someone to this place."),
    ("info_landmark", "Entrance from another map", "Where the player arrives."),
    ("logic_auto", "When the map starts", "Sets things off as soon as the map is loaded."),
    ("logic_relay", "Relay", "Passes one signal on to many things."),
    ("logic_timer", "Timer", "Sets something off again and again."),
    ("logic_pythoncheck", "Question to a script", "Asks a Python script, and goes on with yes or no."),
];

const CLASSES: [(&str, &str); 62] = [
    ("light", "Baked light"),
    ("light_spot", "Baked spotlight"),
    ("light_environment", "Sunlight or moonlight"),
    ("info_node", "Path point"),
    ("info_node_patrol_point", "Patrol point"),
    ("info_node_cover_corner", "Cover at a corner"),
    ("info_node_cover_med", "Cover, half high"),
    ("info_node_cover_low", "Low cover"),
    ("info_node_crosswalk", "Crosswalk"),
    ("info_node_shoot_at", "Place to shoot at"),
    ("info_player_start", "Where the player begins"),
    ("info_teleport_destination", "Where a teleport leads"),
    ("info_target", "Named point"),
    ("point_target", "Named point"),
    ("intersting_place_conversation", "Place to chat"),
    ("keyframe_rope", "Rope, next point"),
    ("move_rope", "Rope"),
    ("camera_keyframe", "Camera, next point"),
    ("camera_track", "Path of a camera"),
    ("camera_cinematic", "Film camera"),
    ("security_camera", "Security camera"),
    ("point_camera", "Camera for a screen"),
    ("scripted_sequence", "Acted scene"),
    ("aiscripted_sequence", "Acted scene"),
    ("aiscripted_schedule", "Order for a character"),
    ("logic_choreographed_scene", "Scene with speech and gestures"),
    ("logic_case", "One of several"),
    ("math_counter", "Counter"),
    ("events_player", "What happens to the player"),
    ("events_world", "What happens in the world"),
    ("env_fade", "Fade the screen"),
    ("env_shake", "Shake the screen"),
    ("env_beam", "Beam or laser"),
    ("env_physimpact", "Push for loose objects"),
    ("env_physexplosion", "Shock wave"),
    ("params_particle", "Settings of an effect"),
    ("params_explosion", "Settings of an explosion"),
    ("prop_haunted", "Haunted object"),
    ("prop_ragdoll", "Dead body"),
    ("prop_padlock", "Padlock"),
    ("prop_radio", "Radio"),
    ("prop_slashable", "Picture that can be slashed"),
    ("prop_dynamic_ornament", "Object worn by another"),
    ("game_sign", "Sign without a model"),
    ("hud_timer", "Countdown on the screen"),
    ("trigger_multiple", "Trigger"),
    ("trigger_once", "Trigger, only once"),
    ("trigger_changelevel", "Way to another map"),
    ("trigger_hurt", "Place that hurts"),
    ("trigger_teleport", "Teleporting place"),
    ("trigger_environmental_audio", "Echo of an area"),
    ("trigger_look", "Trigger for looking at something"),
    ("npc_vhumancombatant", "Human who fights"),
    ("npc_vhumancombatpatrol", "Guard"),
    ("npc_vpedestrian", "Passer-by"),
    ("npc_vdialogpedestrian", "Person to talk to"),
    ("npc_vvampire", "Vampire"),
    ("npc_vcop", "Police officer"),
    ("npc_vtaxidriver", "Taxi driver"),
    ("npc_vcamera", "Moving camera"),
    ("func_door_rotating", "Door"),
    ("func_door", "Sliding door"),
];

/// `env_firesensor` -> `Firesensor`, `npc_VSabbatGunman` -> `Sabbat gunman`, if nobody named it better.
pub fn class_name(class: &str) -> String {
    let low = class.to_ascii_lowercase();
    let known = COMMON.iter().map(|c| (c.0, c.1)).chain(CLASSES).find(|c| c.0 == low);
    if let Some((_, name)) = known {
        return name.to_owned();
    }
    let prefixes = ["npc_V", "npc_", "env_", "prop_", "info_", "point_", "logic_", "func_", "trigger_", "ambient_", "item_", "game_"];
    let rest = prefixes.iter().find_map(|p| class.strip_prefix(p)).unwrap_or(class);
    apart(rest)
}

/// `OnHalfHealth` -> `Half health`
fn apart(name: &str) -> String {
    let mut out = String::new();
    let mut before = ' ';
    for c in name.chars() {
        let c = if c == '_' { ' ' } else { c };
        let starts = (c.is_ascii_uppercase() && (before.is_ascii_lowercase() || before.is_ascii_digit()))
            || (c.is_ascii_digit() && before.is_ascii_alphabetic());
        if starts {
            out.push(' ');
        }
        out.push(if out.is_empty() { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() });
        before = c;
    }
    out
}

const EVENTS: [(&str, &str); 58] = [
    ("OnTrigger", "When it is set off"),
    ("OnStartTouch", "When someone walks in"),
    ("OnEndTouch", "When someone leaves"),
    ("OnMapLoad", "When the map is loaded"),
    ("OnMapSpawn", "When the map starts"),
    ("OnNewGame", "When a new game starts"),
    ("OnBreak", "When it breaks"),
    ("OnOpen", "When it starts to open"),
    ("OnFullyOpen", "When it is open"),
    ("OnClose", "When it starts to close"),
    ("OnFullyClosed", "When it is closed"),
    ("OnDeath", "When it dies"),
    ("OnDamaged", "When it is hurt"),
    ("OnHalfHealth", "When half its health is gone"),
    ("OnHealthChanged", "When its health changes"),
    ("OnFoundPlayer", "When it notices the player"),
    ("OnFoundEnemy", "When it notices an enemy"),
    ("OnLostPlayer", "When it loses sight of the player"),
    ("OnHearCombat", "When it hears a fight"),
    ("OnActivate", "When it is switched on"),
    ("OnDeactivate", "When it is switched off"),
    ("OnPressed", "When it is pressed"),
    ("OnIn", "When it is pushed in"),
    ("OnOut", "When it is out again"),
    ("OnUse", "When it is used"),
    ("OnPlayerUse", "When the player uses it"),
    ("OnUseBegin", "When someone starts using it"),
    ("OnUseEnd", "When someone is done using it"),
    ("OnDialogBegin", "When the conversation begins"),
    ("OnDialogEnd", "When the conversation ends"),
    ("OnTimer", "Each time the time is up"),
    ("OnTimerHigh", "At the timer's upper end"),
    ("OnTimerLow", "At the timer's lower end"),
    ("OnBeginSequence", "When the scene begins"),
    ("OnEndSequence", "When the scene ends"),
    ("OnCompletion", "When it is finished"),
    ("OnReachedKeyframe", "When it reaches this point"),
    ("OnChangeLevel", "When the player leaves the map"),
    ("OnEnterMapHere", "When the player enters here"),
    ("OnTrue", "If the answer is yes"),
    ("OnFalse", "If the answer is no"),
    ("OnSpawnNPC", "When it brings a character"),
    ("OnNPCArrived", "When a character arrives"),
    ("OnNPCLeft", "When a character leaves"),
    ("OnPlayerPickup", "When the player picks it up"),
    ("OnItemRemove", "When something is taken out"),
    ("OnPlayerKilled", "When the player dies"),
    ("OnPlayerTookDamage", "When the player is hurt"),
    ("OnPlayerHasNoBlood", "When the player runs out of blood"),
    ("OnFrenzyBegin", "When the player goes into a frenzy"),
    ("OnFrenzyEnd", "When the frenzy ends"),
    ("OnMasqueradeLevelChanged", "When the Masquerade count changes"),
    ("OnCombatMusicStart", "When a fight begins"),
    ("OnCombatMusicEnd", "When a fight is over"),
    ("OnSkillSuccess", "When the skill is enough"),
    ("OnCorrectPassword", "When the password is right"),
    ("OnReadBegin", "When the player starts reading"),
    ("OnAnimationCompleted", "When the movement is done"),
];

/// `OnStartTouch` -> `When someone walks in`
pub fn event(output: &str) -> String {
    match EVENTS.iter().find(|e| e.0.eq_ignore_ascii_case(output)) {
        Some(e) => e.1.to_owned(),
        None => match output.strip_prefix("On").map(apart).filter(|n| !n.is_empty()) {
            Some(n) => format!("On: {}", n.to_ascii_lowercase()),
            None => output.to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_plain_words() {
        assert_eq!(class_name("npc_VSabbatGunman"), "Sabbat gunman");
        assert_eq!(class_name("npc_VVampire"), "Vampire");
        assert_eq!(class_name("env_firesensor"), "Firesensor");
        assert_eq!(event("OnStartTouch"), "When someone walks in");
        assert_eq!(event("OnActivateDominateLvl2"), "On: activate dominate lvl 2");
        assert_eq!(event("Pain"), "Pain");
    }
}
