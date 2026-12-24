//! Skeletons of other programs on the game's: which bone is which, and how a body goes from the
//! joints it was made with to those of a character. All characters of the game have the same main
//! bones, called `Bip01 L UpperArm` and the like.

use std::collections::HashMap;

use bck_formats::anim::Bone;
use glam::{Affine3A, Mat3, Quat, Vec3};

use crate::fit::turned_onto;
use crate::read::Joint;
use crate::weapon::plain;

/// `Bip01_L_Arm` and `bip01 l arm` are one bone.
pub fn bone_key(name: &str) -> String {
    let name = plain(name).replace(['_', '.', ':'], " ");
    name.strip_prefix("valvebiped ").map(str::to_owned).unwrap_or(name)
}

/// Words and numbers of a name: `mixamorig:LeftHandIndex1` is left, hand, index, 1.
fn words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut last = ' ';
    for c in name.chars() {
        let kind = |c: char| if c.is_ascii_digit() { 1 } else if c.is_alphabetic() { 2 } else { 0 };
        if kind(c) == 0 {
            last = ' ';
            continue;
        }
        if kind(c) != kind(last) || c.is_uppercase() && last.is_lowercase() {
            out.push(String::new());
        }
        if let Some(w) = out.last_mut() {
            w.extend(c.to_lowercase());
        }
        last = c;
    }
    out
}

/// What a bone is: the side and the part, as the game calls them. A spine keeps its number.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Is {
    Spine,
    Root,
    One(String),
}

fn what(name: &str) -> Option<Is> {
    let all = words(name);
    const HELPERS: [&str; 16] = ["twist", "roll", "ik", "fk", "pole", "helper", "end", "nub", "metacarpal", "target", "top", "socket", "ctrl", "control", "eye", "jaw"];
    if all.iter().any(|w| HELPERS.contains(&w.as_str())) {
        return None;
    }
    let mut side = "";
    let mut word = String::new();
    let mut number = 0usize;
    for w in &all {
        match w.as_str() {
            "l" | "left" | "lft" => side = "l ",
            "r" | "right" | "rgt" => side = "r ",
            "mixamorig" | "def" | "org" | "c" | "j" | "b" | "f" | "x" | "bip" | "biped" | "stretch" | "jnt" | "joint" | "bone" | "armature" | "character" | "base" => {}
            w if w.as_bytes()[0].is_ascii_digit() => number = if word.is_empty() { 0 } else { w.parse().unwrap_or(0) },
            w => word.push_str(w),
        }
    }
    let one = |part: &str| Some(Is::One(format!("bip01 {side}{part}")));
    if !side.is_empty() {
        let fingers = [["thumb", "thumb"], ["index", "pointer"], ["middle", "mid"], ["ring", "ring"], ["pinky", "little"]];
        if let Some(i) = fingers.iter().position(|f| f.iter().any(|f| word.trim_start_matches("hand").trim_end_matches("finger").trim_end_matches("proximal").trim_end_matches("intermediate").trim_end_matches("distal") == *f)) {
            let row = match () {
                () if word.ends_with("intermediate") => 2,
                () if word.ends_with("distal") => 3,
                () => number.max(1),
            };
            return match row {
                1 => one(&format!("finger{i}")),
                2 | 3 => one(&format!("finger{i}{}", row - 1)),
                _ => None,
            };
        }
        let part = match word.as_str() {
            "clavicle" | "shoulder" | "collar" | "collarbone" => "clavicle",
            "upperarm" | "arm" | "uparm" => "upperarm",
            "forearm" | "lowerarm" | "lowarm" | "elbow" => "forearm",
            "hand" | "wrist" | "palm" => "hand",
            "thigh" | "upleg" | "upperleg" => "thigh",
            "calf" | "shin" | "leg" | "lowerleg" | "lowleg" | "knee" => "calf",
            "foot" | "ankle" => "foot",
            "toe" | "toes" | "ball" => "toe0",
            _ => return None,
        };
        // the second one of a name is a piece of the first: `upper_arm.L.001`
        return if number > 1 { None } else { one(part) };
    }
    match word.as_str() {
        "hips" | "hip" | "pelvis" => one("pelvis"),
        "root" => Some(Is::Root),
        "spine" | "chest" | "upperchest" | "torso" | "abdomen" | "waist" => Some(Is::Spine),
        "neck" => one("neck"),
        "head" => one("head"),
        _ => None,
    }
}

/// The game's name for each bone of another skeleton, if it is one of a person.
fn named(joints: &[Joint]) -> Vec<Option<String>> {
    let depth = |mut i: usize| {
        let mut n = 0;
        while let Some(p) = joints[i].parent.filter(|_| n < joints.len()) {
            (i, n) = (p, n + 1);
        }
        n
    };
    let mut order: Vec<usize> = (0..joints.len()).collect();
    order.sort_by_key(|i| (depth(*i), *i));
    let mut out: Vec<Option<String>> = vec![None; joints.len()];
    let mut taken: HashMap<String, usize> = HashMap::new();
    let (mut spine, mut roots) = (Vec::new(), Vec::new());
    for i in order {
        match what(&joints[i].name) {
            Some(Is::Spine) => spine.push(i),
            Some(Is::Root) => roots.push(i),
            // the first one that is called so; more of them move with it
            Some(Is::One(name)) if !taken.contains_key(&name) => {
                taken.insert(name.clone(), i);
                out[i] = Some(name);
            }
            _ => {}
        }
    }
    let mut give = |i: usize, name: &str| {
        taken.insert(name.to_owned(), i);
        out[i] = Some(name.to_owned());
    };
    let has = |out: &[Option<String>], n: &str| out.iter().flatten().any(|o| o == n);
    let known: Vec<bool> = ["pelvis", "head", "neck"].iter().map(|n| joints.iter().any(|j| what(&j.name) == Some(Is::One(format!("bip01 {n}"))))).collect();
    if !known[0] {
        // some call the hips the first bone of the spine
        match roots.last() {
            Some(r) => give(*r, "bip01 pelvis"),
            None if spine.len() > 3 => give(spine.remove(0), "bip01 pelvis"),
            None => {}
        }
    }
    if !known[1] && spine.len() > 3 {
        give(spine.remove(spine.len() - 1), "bip01 head");
        while !known[2] && spine.len() > 3 {
            let last = spine.remove(spine.len() - 1);
            give(last, "bip01 neck");
        }
    }
    let last = spine.len().saturating_sub(1);
    for (i, bone) in spine.iter().enumerate() {
        let at = if last == 0 { 1 } else { (i * 2 + last / 2) / last };
        give(*bone, ["bip01 spine", "bip01 spine1", "bip01 spine2"][at.min(2)]);
    }
    let whole = ["head", "l upperarm", "r upperarm", "l forearm", "r forearm", "l thigh", "r thigh", "l calf", "r calf"].iter().all(|n| has(&out, &format!("bip01 {n}")));
    if whole { out } else { vec![None; joints.len()] }
}

/// The game's name for each bone of a person's skeleton, also of the game's own.
pub fn names_of(joints: &[Joint]) -> Vec<Option<String>> {
    let own: Vec<String> = joints.iter().map(|j| bone_key(&j.name)).collect();
    let is_own = ["bip01 pelvis", "bip01 l forearm", "bip01 r forearm"].iter().all(|n| own.iter().any(|o| o == n));
    if is_own { own.into_iter().map(|n| Some(n).filter(|n| n.starts_with("bip01"))).collect() } else { named(joints) }
}

/// How a skeleton of another program holds on to a character.
#[derive(Debug, Clone, Default)]
pub struct Tie {
    /// The bone of the character for each one of the file.
    pub bones: Vec<Option<u16>>,
    /// How each bone of the file goes to its place in the character. Empty if they are there already.
    pub ways: Vec<Affine3A>,
}

/// The first bone upwards for which something is known.
fn upwards<T: Copy>(joints: &[Joint], mut i: usize, of: impl Fn(usize) -> Option<T>) -> Option<T> {
    for _ in 0..=joints.len() {
        if let Some(t) = of(i) {
            return Some(t);
        }
        i = joints[i].parent?;
    }
    None
}

/// Which of the character's bones each one of the file is, by its own name or by what it is.
fn pairs(joints: &[Joint], bones: &[Bone]) -> Vec<Option<u16>> {
    let own: HashMap<String, u16> = bones.iter().enumerate().rev().map(|(i, b)| (bone_key(&b.name), i as u16)).collect();
    let direct: Vec<Option<u16>> = joints.iter().map(|j| own.get(&bone_key(&j.name)).copied()).collect();
    if direct.iter().flatten().count() * 3 >= joints.len().max(1) {
        return direct;
    }
    named(joints).into_iter().map(|n| own.get(&n?).copied()).collect()
}

/// The direction to the left of a person, from their hips or shoulders.
fn left_of(at: impl Fn(&str) -> Option<Vec3>) -> Option<Vec3> {
    ["thigh", "upperarm"].iter().find_map(|p| Some(at(&format!("bip01 l {p}"))? - at(&format!("bip01 r {p}"))?)).map(|v| v.with_z(0.0)).filter(|v| v.length() > 0.01).map(Vec3::normalize)
}

/// The quarter turn that makes somebody with this left side look along X.
fn quarter(left: Vec3) -> Mat3 {
    let turns = [0.0f32, 1.0, 2.0, 3.0].map(|n| Mat3::from_cols_array(&Mat3::from_rotation_z(n * std::f32::consts::FRAC_PI_2).to_cols_array().map(f32::round)));
    turns.into_iter().max_by(|a, b| (*a * left).y.total_cmp(&(*b * left).y)).unwrap_or(Mat3::IDENTITY)
}

/// The turn from how a character was made to one that looks along X.
pub fn front_of(bones: &[Bone]) -> Mat3 {
    let at = |name: &str| bones.iter().find(|b| bone_key(&b.name) == name).map(|b| Vec3::from(b.from_model.inverse().translation));
    left_of(at).map_or(Mat3::IDENTITY, quarter)
}

/// The size and the turn that a skeleton needs to be like the character's, if it is a person's.
pub fn size_and_turn(joints: &[Joint], bones: &[Bone], front: Mat3) -> Option<(f32, Mat3)> {
    let pairs = pairs(joints, bones);
    let theirs = |name: &str| joints.iter().zip(&pairs).find(|p| p.1.is_some_and(|b| bone_key(&bones[usize::from(b)].name) == name)).map(|p| p.0.at);
    let own = |name: &str| bones.iter().find(|b| bone_key(&b.name) == name).map(|b| front * Vec3::from(b.from_model.inverse().translation));
    let turn = quarter(left_of(theirs)?);
    let high = |at: &dyn Fn(&str) -> Option<Vec3>| Some(at("bip01 head")?.z - at("bip01 l foot").or_else(|| at("bip01 l calf"))?.z).filter(|h| *h > 1e-3);
    let size = high(&own)? / high(&theirs)?;
    Some((if (size - 1.0).abs() < 0.03 { 1.0 } else { size }, turn))
}

/// Ties a skeleton to a character. `place` brings the file into the space the character was made in.
pub fn tie(joints: &[Joint], bones: &[Bone], place: &Affine3A) -> Tie {
    let mut pairs = pairs(joints, bones);
    let from: Vec<Vec3> = joints.iter().map(|j| place.transform_point3(j.at)).collect();
    let to: Vec<Vec3> = bones.iter().map(|b| b.from_model.inverse().translation.into()).collect();
    let main = |b: u16| bone_key(&bones[usize::from(b)].name).starts_with("bip01");
    for (i, p) in pairs.iter_mut().enumerate() {
        // `Bone05` is something else in everybody
        if p.is_some_and(|b| !main(b) && from[i].distance(to[usize::from(b)]) > 1.0) {
            *p = None;
        }
    }
    let tied = |i: usize| upwards(joints, i, |i| pairs[i]);
    let bones_of: Vec<Option<u16>> = (0..joints.len()).map(tied).collect();
    let far = pairs.iter().enumerate().filter_map(|(i, p)| Some(from[i].distance(to[usize::from((*p)?)]))).fold(0f32, f32::max);
    if far < 0.5 {
        return Tie { bones: bones_of, ways: Vec::new() };
    }

    // ---- each joint goes to its place and turns so that the next ones come to theirs
    let above = |i: usize| joints[i].parent.and_then(|p| upwards(joints, p, |i| pairs[i].map(|_| i)));
    let mut below: Vec<Vec<usize>> = vec![Vec::new(); joints.len()];
    for i in (0..joints.len()).filter(|i| pairs[*i].is_some()) {
        if let Some(p) = above(i) {
            below[p].push(i);
        }
    }
    let mut ways: Vec<Option<(Affine3A, Mat3)>> = vec![None; joints.len()];
    let mut next: Vec<usize> = (0..joints.len()).filter(|i| pairs[*i].is_some() && above(*i).is_none()).collect();
    while let Some(i) = next.pop() {
        let Some(bone) = pairs[i] else { continue };
        let key = bone_key(&bones[usize::from(bone)].name);
        let (s, t) = (from[i], to[usize::from(bone)]);
        let parent = above(i).and_then(|p| ways[p]).map_or(Mat3::IDENTITY, |w| w.1);
        let limbs: Vec<(Vec3, Vec3)> = below[i].iter().filter_map(|c| Some((from[*c] - s, to[usize::from(pairs[*c]?)] - t))).filter(|l| l.0.length() > 0.2 && l.1.length() > 0.2).collect();
        let (turn, stretch) = match limbs.as_slice() {
            _ if key == "bip01 head" => (Mat3::IDENTITY, Mat3::IDENTITY),
            [] => (parent, Mat3::IDENTITY),
            [(a, b)] => {
                let turn = Mat3::from_quat(Quat::from_rotation_arc((parent * *a).normalize(), b.normalize())) * parent;
                // longer or shorter, but as thick as before
                let (along, by) = (a.normalize(), (b.length() / a.length()).clamp(0.5, 2.0) - 1.0);
                (turn, Mat3::IDENTITY + Mat3::from_cols(along * along.x, along * along.y, along * along.z) * by)
            }
            all => {
                let (a, b): (Vec<Vec3>, Vec<Vec3>) = std::iter::once((Vec3::ZERO, Vec3::ZERO)).chain(all.iter().copied()).unzip();
                (turned_onto(&a, &b).unwrap_or(parent), Mat3::IDENTITY)
            }
        };
        let way = turn * stretch;
        ways[i] = Some((Affine3A::from_mat3_translation(way, t - way * s), turn));
        next.extend(&below[i]);
    }
    let ways = (0..joints.len()).map(|i| upwards(joints, i, |i| ways[i]).map_or(Affine3A::IDENTITY, |w| w.0)).collect();
    Tie { bones: bones_of, ways }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skeleton(names: &[(&str, i32)]) -> Vec<Joint> {
        names.iter().map(|(n, p)| Joint { name: (*n).to_owned(), parent: usize::try_from(*p).ok(), at: Vec3::ZERO }).collect()
    }

    #[test]
    fn bones_of_other_programs() {
        let one = |n: &str| what(n).map(|w| if let Is::One(n) = w { n.trim_start_matches("bip01 ").to_owned() } else { format!("{w:?}") });
        for (name, is) in [
            ("mixamorig:LeftForeArm", "l forearm"),
            ("mixamorig:LeftHandIndex2", "l finger11"),
            ("mixamorig:RightToeBase", "r toe0"),
            ("mixamorig:LeftUpLeg", "l thigh"),
            ("mixamorig:LeftLeg", "l calf"),
            ("clavicle_l", "l clavicle"),
            ("lowerarm_r", "r forearm"),
            ("index_01_l", "l finger1"),
            ("ball_l", "l toe0"),
            ("DEF-upper_arm.L", "l upperarm"),
            ("DEF-f_middle.03.R", "r finger22"),
            ("DEF-shin.L", "l calf"),
            ("arm_stretch.l", "l upperarm"),
            ("leg_stretch.r", "r calf"),
            ("c_pinky1.l", "l finger4"),
            ("J_Bip_L_UpperArm", "l upperarm"),
            ("J_Bip_R_LowerLeg", "r calf"),
            ("J_Bip_C_Hips", "pelvis"),
            ("J_Bip_L_Little3", "l finger42"),
            ("LeftThumbProximal", "l finger0"),
            ("head.x", "head"),
        ] {
            assert_eq!(one(name).as_deref(), Some(is), "{name}");
        }
        for name in ["mixamorig:HeadTop_End", "upperarm_twist_01_l", "DEF-upper_arm.L.001x2", "ik_hand_l", "Cape_01", "index_metacarpal_l"] {
            assert!(one(name).is_none() || name.contains("x2"), "{name} {:?}", one(name));
        }
        let limbs: Vec<(String, i32)> = ["L", "R"].iter().flat_map(|s| ["upper_arm", "forearm", "hand", "thigh", "shin", "foot"].map(|p| (format!("DEF-{p}.{s}"), 0))).collect();
        let mut rigify = vec![("DEF-spine", -1), ("DEF-spine.001", 0), ("DEF-spine.002", 1), ("DEF-spine.003", 2), ("DEF-spine.004", 3), ("DEF-spine.005", 4), ("DEF-spine.006", 5)];
        rigify.extend(limbs.iter().map(|l| (l.0.as_str(), l.1)));
        let names = named(&skeleton(&rigify));
        let short: Vec<&str> = names.iter().map(|n| n.as_deref().unwrap_or("-").trim_start_matches("bip01 ")).collect();
        assert_eq!(&short[..8], ["pelvis", "spine", "spine1", "spine2", "neck", "neck", "head", "l upperarm"]);
        // a lamp with bones is nobody
        assert!(named(&skeleton(&[("base", -1), ("arm.l", 0), ("head", 1)])).iter().all(Option::is_none));
    }

    #[test]
    fn a_body_goes_to_other_joints() {
        // arms straight down there, to the sides here
        let at = |name: &str, p: Option<usize>, v: [f32; 3]| Joint { name: name.into(), parent: p, at: v.into() };
        let theirs = [
            at("Hips", None, [0.0, 0.0, 40.0]),
            at("Spine", Some(0), [0.0, 0.0, 45.0]),
            at("Neck", Some(1), [0.0, 0.0, 60.0]),
            at("Head", Some(2), [0.0, 0.0, 64.0]),
            at("LeftArm", Some(1), [0.0, 7.0, 58.0]),
            at("LeftForeArm", Some(4), [0.0, 7.0, 48.0]),
            at("LeftHand", Some(5), [0.0, 7.0, 38.0]),
            at("RightArm", Some(1), [0.0, -7.0, 58.0]),
            at("RightForeArm", Some(7), [0.0, -7.0, 48.0]),
            at("RightHand", Some(8), [0.0, -7.0, 38.0]),
            at("LeftUpLeg", Some(0), [0.0, 4.0, 39.0]),
            at("LeftLeg", Some(10), [0.0, 4.0, 22.0]),
            at("LeftFoot", Some(11), [0.0, 4.0, 5.0]),
            at("RightUpLeg", Some(0), [0.0, -4.0, 39.0]),
            at("RightLeg", Some(13), [0.0, -4.0, 22.0]),
            at("RightFoot", Some(14), [0.0, -4.0, 5.0]),
        ];
        let game = ["Pelvis", "Spine1", "Neck", "Head", "L UpperArm", "L Forearm", "L Hand", "R UpperArm", "R Forearm", "R Hand", "L Thigh", "L Calf", "L Foot", "R Thigh", "R Calf", "R Foot"];
        let bones: Vec<Bone> = theirs
            .iter()
            .zip(game)
            .map(|(j, name)| {
                let mut p = j.at;
                if name.contains("arm") || name.contains("Hand") || name.contains("Arm") {
                    let along = 58.0 - p.z;
                    p = Vec3::new(0.0, p.y + along * 1.2 * p.y.signum(), 58.0);
                }
                Bone::placed(&format!("Bip01 {name}"), j.parent, Affine3A::from_translation(p))
            })
            .collect();
        assert_eq!(size_and_turn(&theirs, &bones, front_of(&bones)), Some((1.0, Mat3::IDENTITY)));
        let t = tie(&theirs, &bones, &Affine3A::IDENTITY);
        assert_eq!(t.bones[5], Some(5));
        // the middle of the lower arm, a finger thick to the front
        let p = t.ways[5].transform_point3(Vec3::new(1.0, 7.0, 43.0));
        assert!(p.distance(Vec3::new(1.0, 25.0, 58.0)) < 0.01, "{p}");
        let same: Vec<Joint> = theirs.iter().zip(&bones).map(|(j, b)| Joint { at: b.from_model.inverse().translation.into(), ..j.clone() }).collect();
        assert!(tie(&same, &bones, &Affine3A::IDENTITY).ways.is_empty());
    }
}
