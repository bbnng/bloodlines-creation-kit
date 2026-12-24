//! The editor's model of a game: the open map with undo, its assets, and saving into BLSE mods.

pub mod assets;
pub mod catalog;
mod check;
mod conflicts;
mod data_files;
mod export;
pub mod effects;
pub mod item_form;
mod items;
mod links;
mod load;
mod mod_files;
mod pick;
pub mod outfits;
pub mod quests;
mod recovery;
mod replace;
mod scene;
mod script_check;
mod search;
pub mod shops;
pub mod stat_sheets;
pub mod voices;

pub use assets::{Batch, Blend, Mesh, load_mdl};
pub use check::{KnownProblems, Problem, ProblemKind, check_map, known_problems};
pub use conflicts::{Clash, Conflict, find_conflicts};
pub use data_files::{DataFile, block_title, is_data_file, load_data, save_data, save_text, value_problem};
pub use export::{EntitySource, export_dialogue, load_dialogue, new_dialogue_problem};
pub use items::{class_problem, create_item, ground_model, new_items, item_class_of, template_problem};
pub use links::SPECIAL_TARGETS;
pub use mod_files::{ExportReport, clean_mod_folder, files_changed_by, is_in_mod, remove_from_mod, write_into_mod};
pub use load::{Framing, LoadedMap};
pub use pick::Hit;
pub use replace::{Replaced, Replacement, lines_of_mod, replace};
pub use script_check::{ScriptProblem, ScriptProblemKind, ScriptWorld, check_scripts};
pub use search::{Found, GameText, TextFile, TextSort};
pub use scene::{
    Kind, MARKER_HALF, ProjectScene, SceneEntity, SceneEntityId, TransformDrag, Visibility,
    format_vec3, parse_vec3,
};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Quat, Vec3};

    fn entity(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn several_edits_as_one_step_and_numbers_that_stay() {
        let mut scene = ProjectScene::default();
        let ids = scene.insert("Add", vec![entity(&[("classname", "a")]), entity(&[("classname", "b")]), entity(&[("classname", "c")])]);
        scene.select([ids[1]]);
        scene.delete_selected();
        assert_eq!(ids.iter().map(|id| ProjectScene::number_of(*id)).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!([0, 1, 2, 3].map(|n| scene.by_number(n)), [Some(ids[0]), None, Some(ids[2]), None]);
        scene.as_one("Both", |s| {
            s.set_property(&[ids[0]], "x", "1", None);
            s.set_property(&[ids[0], ids[2]], "x", "2", None);
        });
        assert_eq!((scene.undo_label(), scene.get(ids[0]).unwrap().get("x")), (Some("Both"), Some("2")));
        scene.undo();
        assert_eq!((scene.get(ids[0]).unwrap().get("x"), scene.get(ids[2]).unwrap().get("x"), scene.undo_label()), (None, None, Some("Delete")));
        scene.redo();
        assert_eq!(scene.get(ids[2]).unwrap().get("x"), Some("2"));
    }

    #[test]
    fn edits_undo_and_redo_as_one_step_each() {
        let mut scene = ProjectScene::default();
        let ids = scene.insert(
            "Add",
            vec![
                entity(&[("classname", "npc_a"), ("targetname", "a"), ("origin", "0 0 0")]),
                entity(&[("classname", "prop_b"), ("origin", "10 0 0"), ("angles", "0 90 0"), ("parentname", "a")]),
            ],
        );
        assert_eq!(scene.pending_edit_counts(), (2, 0, 0));
        // turning a group: the second goes around the first (the active one is last selected)
        scene.select([ids[1], ids[0]]);
        let drag = scene.begin_transform().unwrap();
        scene.update_transform(&drag, Vec3::ZERO, Quat::from_rotation_z(90f32.to_radians()));
        assert!(scene.finish_transform(drag, "Rotate"));
        assert_eq!(scene.entities[ids[1]].get("origin"), Some("0 10 0"));
        assert_eq!(scene.entities[ids[1]].get("angles"), Some("0 180 0"));
        // a copy of both keeps the link between the copies
        let copies = scene.duplicate_selected(Vec3::Z);
        let (a, b) = (&scene.entities[copies[1]], &scene.entities[copies[0]]);
        assert_eq!((a.name.as_str(), b.get("parentname")), ("a_1", Some("a_1")));
        // text round trip
        let text = scene.copy_text();
        assert_eq!(scene.paste_text(&text, None).len(), 2);
        let count = scene.active_entities().count();
        assert_eq!(count, 6);
        for expected in [4, 2, 2, 0] {
            assert!(scene.undo());
            assert_eq!(scene.active_entities().count(), expected);
        }
        assert!(!scene.undo());
        while scene.redo() {}
        assert_eq!(scene.active_entities().count(), count);
        // a drag that ends where it began is no edit
        scene.select([ids[0]]);
        let label = scene.undo_label().map(str::to_owned);
        let drag = scene.begin_transform().unwrap();
        scene.update_transform(&drag, Vec3::X, Quat::IDENTITY);
        scene.update_transform(&drag, Vec3::ZERO, Quat::IDENTITY);
        assert!(!scene.finish_transform(drag, "Move"));
        assert_eq!(scene.undo_label().map(str::to_owned), label);
    }

    #[test]
    fn objects_go_back_to_what_the_game_has() {
        let mut scene = ProjectScene::default();
        let own = |name: &str| entity(&[("classname", "door"), ("targetname", name)]);
        let base = |name: &str| bck_formats::bsp::BspEntity { properties: own(name) };
        scene.base_entities = vec![base("a"), base("b")];
        let ids = scene.insert("x", vec![own("a2"), own("b2"), own("new")]);
        for (i, id) in ids[..2].iter().enumerate() {
            scene.entities[*id].source = Some(EntitySource::Map(i));
        }
        scene.select(ids.clone());
        assert!(scene.reset_selected());
        assert_eq!(ids.iter().map(|i| scene.entities[*i].name.as_str()).collect::<Vec<_>>(), ["a", "b", "new"]);
        assert!(!scene.reset_selected() && scene.undo());
        assert_eq!(scene.entities[ids[1]].name, "b2");
    }

    #[test]
    fn numbers_are_written_the_way_the_game_writes_them() {
        assert_eq!(format_vec3(Vec3::new(12.5, -0.001, 100.0), 2), "12.5 0 100");
        assert_eq!(parse_vec3("1 2.5 -3"), Some(Vec3::new(1.0, 2.5, -3.0)));
        assert_eq!(parse_vec3("1 2"), None);
    }

    #[test]
    fn clicks_find_what_is_in_front() {
        let mut scene = ProjectScene::default();
        let ids = scene.insert(
            "Add",
            vec![
                entity(&[("classname", "light"), ("origin", "100 0 0")]),
                entity(&[("classname", "light"), ("origin", "200 0 0")]),
            ],
        );
        let show = Visibility::default();
        assert_eq!(scene.pick(Vec3::ZERO, Vec3::X, &show, false), vec![ids[0]]);
        assert_eq!(scene.pick(Vec3::ZERO, Vec3::X, &show, true), ids);
        assert!(scene.pick(Vec3::ZERO, Vec3::Y, &show, true).is_empty());
    }
}
