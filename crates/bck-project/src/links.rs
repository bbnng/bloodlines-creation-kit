//! How the entities of a map hang together: who sets off whom.

use bck_formats::connection::Connection;

use crate::scene::{ProjectScene, SceneEntity, SceneEntityId};

/// Names that mean someone only the running game knows.
pub const SPECIAL_TARGETS: [&str; 4] = ["!activator", "!caller", "!player", "!self"];

impl SceneEntity {
    /// The outputs with their place among the properties.
    pub fn connections(&self) -> impl Iterator<Item = (usize, &str, Connection)> {
        self.properties.iter().enumerate().filter_map(|(i, (key, value))| {
            let looks_like_one = key.get(..2).is_some_and(|k| k.eq_ignore_ascii_case("on") || k.eq_ignore_ascii_case("ou"));
            let connection = looks_like_one.then(|| Connection::parse(value)).flatten()?;
            Some((i, key.as_str(), connection))
        })
    }

    /// Whether a target name means this entity. A `*` at the end stands for anything.
    pub fn is_called(&self, name: &str) -> bool {
        if self.name.is_empty() || name.is_empty() {
            return false;
        }
        match name.strip_suffix('*') {
            Some(start) => self.name.get(..start.len()).is_some_and(|s| s.eq_ignore_ascii_case(start)),
            None => self.name.eq_ignore_ascii_case(name),
        }
    }
}

impl ProjectScene {
    /// The entities a target name means, for an output of `from`.
    pub fn called(&self, name: &str, from: SceneEntityId) -> Vec<SceneEntityId> {
        if name.eq_ignore_ascii_case("!self") {
            return vec![from];
        }
        self.active_entities().filter(|(_, e)| e.is_called(name)).map(|(id, _)| id).collect()
    }

    /// Outputs of other entities that reach this one: who, and when.
    pub fn set_off_by(&self, id: SceneEntityId) -> Vec<(SceneEntityId, String)> {
        let Some(ent) = self.get(id).filter(|e| !e.name.is_empty()) else { return Vec::new() };
        let mut out = Vec::new();
        for (other, from) in self.active_entities() {
            for (_, when, c) in from.connections() {
                if ent.is_called(&c.target) {
                    out.push((other, when.to_owned()));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_found_in_both_directions() {
        let mut scene = ProjectScene::default();
        let ent = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        let ids = scene.insert(
            "x",
            vec![
                ent(&[("classname", "func_button"), ("OnPressed", "door_*,Open,,0,-1,,"), ("OnIn", ",,,0,-1,f(),"), ("model", "a,b,c,0,1")]),
                ent(&[("classname", "func_door"), ("targetname", "Door_1")]),
                ent(&[("classname", "func_door"), ("targetname", "Door_2"), ("OnOpen", "!self,Lock,,0,-1,,")]),
                ent(&[("classname", "func_door"), ("targetname", "do")]),
            ],
        );
        assert_eq!(scene.get(ids[0]).unwrap().connections().count(), 2);
        assert_eq!(scene.called("door_*", ids[0]), ids[1..3]);
        assert_eq!(scene.called("!self", ids[2]), [ids[2]]);
        assert_eq!(scene.set_off_by(ids[2]), [(ids[0], "OnPressed".to_owned())]);
        assert!(scene.set_off_by(ids[0]).is_empty());
    }
}
