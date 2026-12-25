//! Plain words for the game's own names of things: what a class is, when an output happens.

/// What people put into maps, the most wanted first: class, name, what it is good for.
pub const COMMON: [(&str, &str, &str); 30] = [
    ("prop_dynamic", "Static prop", "Non-moving model such as furniture, machines, or statues."),
    ("prop_physics", "Physics prop", "Simulated object that can fall or be pushed around."),
    ("prop_destructable", "Destructible prop", "Breaks apart when damaged."),
    ("item_container", "Container", "Holds items the player can loot."),
    ("item_container_animated", "Animated container", "Container with an opening lid or door animation."),
    ("item_container_lock", "Container lock", "Locks a container until picked or unlocked with a key."),
    ("prop_doorknob", "Doorknob", "Allows opening or lockpicking a door."),
    ("prop_doorknob_electronic", "Electronic doorknob", "Opens a door via keycard or linked computer."),
    ("prop_keypad", "Keypad", "Code-locked keypad."),
    ("prop_switch", "Switch", "Toggleable switch that fires connections."),
    ("prop_button", "Button", "Press-button that fires connections."),
    ("prop_hacking", "Computer terminal", "Readable and hackable computer."),
    ("prop_sign", "Sign or note", "Interactive prop displaying text when examined."),
    ("inspection_node", "Inspection node", "Shows a short description when inspected."),
    ("light_dynamic", "Dynamic light", "Real-time light that works without rebaking the map."),
    ("env_sprite", "Glow sprite", "Light halo or billboard sprite."),
    ("point_spotlight", "Spotlight beam", "Visible volumetric cone of light."),
    ("env_particle", "Particle effect", "Plays a particle effect (smoke, fire, sparks)."),
    ("point_explosion", "Explosion", "Triggers an explosion when fired."),
    ("ambient_generic", "Ambient sound", "Plays an audio file at this location."),
    ("ambient_soundscheme", "Sound scheme", "Area background ambience and music."),
    ("infodecal", "Wall decal", "Poster, stain, or graffiti projected onto a surface."),
    ("npc_maker", "NPC spawner", "Spawns new NPCs at runtime."),
    ("intersting_place", "Ambient marker", "Spot where NPCs idle (smoking, leaning, using a phone)."),
    ("point_teleport", "Teleporter", "Teleports an entity to this position."),
    ("info_landmark", "Level landmark", "Reference point for level transitions."),
    ("logic_auto", "Map start trigger", "Fires connections automatically when the map loads."),
    ("logic_relay", "Logic relay", "Forwards a trigger to multiple targets."),
    ("logic_timer", "Logic timer", "Fires connections on a repeating interval."),
    ("logic_pythoncheck", "Python check", "Evaluates a Python condition and fires OnTrue or OnFalse."),
];

const CLASSES: [(&str, &str); 62] = [
    ("light", "Baked light"),
    ("light_spot", "Baked spotlight"),
    ("light_environment", "Environment light"),
    ("info_node", "Path node"),
    ("info_node_patrol_point", "Patrol point"),
    ("info_node_cover_corner", "Corner cover"),
    ("info_node_cover_med", "Medium cover"),
    ("info_node_cover_low", "Low cover"),
    ("info_node_crosswalk", "Crosswalk node"),
    ("info_node_shoot_at", "Aim target"),
    ("info_player_start", "Player spawn"),
    ("info_teleport_destination", "Teleport destination"),
    ("info_target", "Named target"),
    ("point_target", "Named target"),
    ("intersting_place_conversation", "Conversation spot"),
    ("keyframe_rope", "Rope keyframe"),
    ("move_rope", "Rope start"),
    ("camera_keyframe", "Camera keyframe"),
    ("camera_track", "Camera track"),
    ("camera_cinematic", "Cinematic camera"),
    ("security_camera", "Security camera"),
    ("point_camera", "Monitor camera"),
    ("scripted_sequence", "Scripted sequence"),
    ("aiscripted_sequence", "AI scripted sequence"),
    ("aiscripted_schedule", "AI schedule"),
    ("logic_choreographed_scene", "Choreographed scene"),
    ("logic_case", "Logic case"),
    ("math_counter", "Counter"),
    ("events_player", "Player events"),
    ("events_world", "World events"),
    ("env_fade", "Screen fade"),
    ("env_shake", "Screen shake"),
    ("env_beam", "Beam / laser"),
    ("env_physimpact", "Physics impulse"),
    ("env_physexplosion", "Physics explosion"),
    ("params_particle", "Particle settings"),
    ("params_explosion", "Explosion settings"),
    ("prop_haunted", "Haunted prop"),
    ("prop_ragdoll", "Ragdoll"),
    ("prop_padlock", "Padlock"),
    ("prop_radio", "Radio"),
    ("prop_slashable", "Slashable painting"),
    ("prop_dynamic_ornament", "Attached ornament"),
    ("game_sign", "Invisible sign"),
    ("hud_timer", "HUD countdown"),
    ("trigger_multiple", "Trigger (repeatable)"),
    ("trigger_once", "Trigger (once)"),
    ("trigger_changelevel", "Level transition"),
    ("trigger_hurt", "Damage volume"),
    ("trigger_teleport", "Teleport volume"),
    ("trigger_environmental_audio", "Audio reverb zone"),
    ("trigger_look", "Look trigger"),
    ("npc_vhumancombatant", "Human combatant"),
    ("npc_vhumancombatpatrol", "Patrolling guard"),
    ("npc_vpedestrian", "Pedestrian"),
    ("npc_vdialogpedestrian", "Dialogue pedestrian"),
    ("npc_vvampire", "Vampire"),
    ("npc_vcop", "Police officer"),
    ("npc_vtaxidriver", "Taxi driver"),
    ("npc_vcamera", "Moving camera"),
    ("func_door_rotating", "Rotating door"),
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
    ("OnTrigger", "When triggered"),
    ("OnStartTouch", "When entered"),
    ("OnEndTouch", "When exited"),
    ("OnMapLoad", "On map load"),
    ("OnMapSpawn", "On map start"),
    ("OnNewGame", "On new game"),
    ("OnBreak", "When broken"),
    ("OnOpen", "When opening"),
    ("OnFullyOpen", "When fully open"),
    ("OnClose", "When closing"),
    ("OnFullyClosed", "When fully closed"),
    ("OnDeath", "On death"),
    ("OnDamaged", "When damaged"),
    ("OnHalfHealth", "At half health"),
    ("OnHealthChanged", "When health changes"),
    ("OnFoundPlayer", "When spotting player"),
    ("OnFoundEnemy", "When spotting enemy"),
    ("OnLostPlayer", "When losing sight of player"),
    ("OnHearCombat", "When hearing combat"),
    ("OnActivate", "When activated"),
    ("OnDeactivate", "When deactivated"),
    ("OnPressed", "When pressed"),
    ("OnIn", "When pushed in"),
    ("OnOut", "When released"),
    ("OnUse", "When used"),
    ("OnPlayerUse", "When player uses"),
    ("OnUseBegin", "When use begins"),
    ("OnUseEnd", "When use ends"),
    ("OnDialogBegin", "When dialogue starts"),
    ("OnDialogEnd", "When dialogue ends"),
    ("OnTimer", "On timer tick"),
    ("OnTimerHigh", "On timer high"),
    ("OnTimerLow", "On timer low"),
    ("OnBeginSequence", "When sequence starts"),
    ("OnEndSequence", "When sequence ends"),
    ("OnCompletion", "When completed"),
    ("OnReachedKeyframe", "At keyframe"),
    ("OnChangeLevel", "On level change"),
    ("OnEnterMapHere", "When entering map here"),
    ("OnTrue", "If true"),
    ("OnFalse", "If false"),
    ("OnSpawnNPC", "When spawning NPC"),
    ("OnNPCArrived", "When NPC arrives"),
    ("OnNPCLeft", "When NPC leaves"),
    ("OnPlayerPickup", "When picked up"),
    ("OnItemRemove", "When item removed"),
    ("OnPlayerKilled", "When player dies"),
    ("OnPlayerTookDamage", "When player takes damage"),
    ("OnPlayerHasNoBlood", "When player has no blood"),
    ("OnFrenzyBegin", "When frenzy starts"),
    ("OnFrenzyEnd", "When frenzy ends"),
    ("OnMasqueradeLevelChanged", "On Masquerade change"),
    ("OnCombatMusicStart", "When combat starts"),
    ("OnCombatMusicEnd", "When combat ends"),
    ("OnSkillSuccess", "On skill check success"),
    ("OnCorrectPassword", "On correct password"),
    ("OnReadBegin", "When player reads"),
    ("OnAnimationCompleted", "When animation ends"),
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
        assert_eq!(event("OnStartTouch"), "When entered");
        assert_eq!(event("OnActivateDominateLvl2"), "On: activate dominate lvl 2");
        assert_eq!(event("Pain"), "Pain");
    }
}
