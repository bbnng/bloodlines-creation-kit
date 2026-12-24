//! The arms of a whole person as the hands that the player sees before them.
//!
//! The game's hands have a skeleton with the names of a person's bones, but one joint further out:
//! what is called clavicle there is the upper arm, the forearm is the palm, and `Finger2` is the
//! second joint of that finger, whose first is a `Dummy` (for the little finger, the hand). They
//! are larger than a person's too, and half closed.
//!
//! A mesh that is bent into another pose loses at each joint, and the game bends it once more. So
//! the arms stay as straight as they were made and only get the size of the game's hands; then the
//! skeleton is told where its bones are in them. A man's right hand was made half closed, and closed
//! fingers do not tell how they are turned. All hands have the same bones and movements, so that is
//! read from a woman's hands, which were made open.

use std::collections::HashMap;
use std::io::Cursor;

use bck_project::outfits::plain_hands;
use bck_vfs::VirtualFs;
use glam::{Affine3A, Mat3, Quat, Vec3};
use image::ImageFormat;

use crate::blender::Parcel;
use crate::body::Body;
use crate::fit::turned_onto;
use crate::read::{Joint, NO_BONES, Picture, Source, SourceMaterial, Vertex, shares};
use crate::tie::{bone_key, names_of};

/// Whether the file has a whole person's skeleton, and not only hands.
pub fn is_person(source: &Source) -> bool {
    let names = names_of(&source.bones);
    ["head", "l upperarm", "r upperarm"].iter().all(|n| names.iter().flatten().any(|o| *o == format!("bip01 {n}")))
}

/// A model of the game as if it came from a file.
pub fn source_of(parcel: &Parcel) -> Source {
    let materials = parcel.looks.iter().map(|l| {
        let mut bytes = Vec::new();
        let done = l.picture.as_ref().is_some_and(|p| p.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).is_ok());
        let name = l.name.rsplit('/').next().unwrap_or(&l.name).to_owned();
        SourceMaterial { name, picture: done.then_some(Picture::Inside(bytes)), missing: None, color: [0.7, 0.7, 0.7, 1.0], two_sided: false, see_through: l.see_through }
    });
    let mut parts = Vec::new();
    for (i, o) in parcel.objects.iter().enumerate() {
        parts.extend(o.parts.iter().map(|(look, all)| (*look, all.iter().map(|t| t.map(|v| Vertex { object: i as u16, ..v })).collect())));
    }
    Source {
        materials: materials.collect(),
        parts,
        objects: parcel.objects.iter().map(|o| o.name.clone()).collect(),
        bones: parcel.bones.iter().map(|b| Joint { name: b.name.clone(), parent: b.parent, at: b.place.translation.into() }).collect(),
    }
}

/// So much of a sleeve goes on after the wrist.
const CUFF: f32 = 0.25;
/// So much of what is thicker than the arms of the game's hands is left, and from when on.
const CLOTH: f32 = 0.35;
const LOOSE: f32 = 1.15;

/// How a bone of the arm becomes one of the hands.
struct Way {
    from: usize,
    to: usize,
    joint: Vec3,
    /// Where the joint is when the arm has the size of the game's hands.
    sized: Vec3,
    size: f32,
    /// The way to the next joint, how far it is, and how many times as far in the hands.
    next: Option<(Vec3, f32, f32)>,
    /// From there to its place in the hands as those were made.
    held: Affine3A,
    side: usize,
    /// How many bones of the arm are above it, if it is one of the arm.
    limb: Option<f32>,
    /// How much of what hangs over the next joint is left.
    over: f32,
    /// How thick a sleeve may be at the joint and at the next one.
    thick: Option<(f32, f32)>,
    /// Places in the palm and how far they are from where the game's hands have them.
    pulls: Vec<(Vec3, Vec3)>,
}

impl Way {
    /// A palm is as wide as the game's: each part of it goes with the nearest root of a finger.
    fn pulled(&self, at: Vec3) -> Vec3 {
        let (sum, all) = self.pulls.iter().fold((Vec3::ZERO, 0.0f32), |(sum, all), (there, by)| {
            let near = 1.0 / (at.distance_squared(*there) + 0.05);
            (sum + *by * near, all + near)
        });
        at + sum / all.max(1e-6)
    }

    /// Only what is between the joints gets longer, and a cuff that hangs over the hand gets shorter:
    /// so near the eyes it would cover the hand and what it holds.
    fn go(&self, at: Vec3, normal: Vec3) -> (Vec3, Vec3) {
        let by = at - self.joint;
        let Some((along, long, times)) = self.next else { return (self.pulled(self.sized + by * self.size), normal) };
        let far = by.dot(along);
        let there = far.min(0.0) * self.size + far.clamp(0.0, long) * times + (far - long).max(0.0) * self.size * self.over;
        let times = if (0.0..long).contains(&far) { times } else { self.size };
        let slope = normal.dot(along);
        let normal = (normal - along * slope) / self.size + along * slope / times;
        let mut aside = (by - along * far) * self.size;
        if let Some((first, last)) = self.thick {
            let most = first + (last - first) * (far / long).clamp(0.0, 1.0);
            let much = aside.length();
            if much > most {
                aside *= (most + (much - most) * CLOTH) / much;
            }
        }
        (self.sized + aside + along * there, normal.normalize_or_zero())
    }
}

/// The ball of the thumb. In many bodies it hangs on the palm alone, and would stay behind when the
/// thumb goes round a grip. So it is shared between the two as in the game's hands.
struct Ball {
    palm: usize,
    thumb: usize,
    /// The points of the game's open hand and how much of each goes with the thumb.
    all: Vec<(Vec3, f32)>,
}

impl Ball {
    fn moves(&self, at: Vec3) -> f32 {
        let (sum, all) = self.all.iter().fold((0.0f32, 1e-9f32), |(sum, all), (there, moves)| {
            let near = (at.distance_squared(*there) + 0.02).powi(-2);
            (sum + moves * near, all + near)
        });
        sum / all
    }
}

fn joints_of(body: &Body) -> Vec<Joint> {
    body.model.bones.iter().map(|b| Joint { name: b.name.clone(), parent: b.parent, at: body.front * Vec3::from(b.from_model.inverse().translation) }).collect()
}

/// The arms of a person for the game's hands, and those hands with their skeleton in these arms.
pub fn arms_of(vfs: &VirtualFs, source: &Source, hands: &Body) -> Result<(Source, Body), String> {
    let open = Body::read(vfs, plain_hands(true), None)?;
    let mine = joints_of(hands);
    let names = names_of(&source.bones);
    let theirs = |name: &str| names.iter().position(|n| n.as_deref() == Some(name));
    let joints = joints_of(&open);
    let own = |name: &str| joints.iter().position(|j| bone_key(&j.name) == name);

    let mut ways: Vec<Way> = Vec::new();
    // how far up the game's arms go, in bones from the shoulder
    let mut ends = [f32::INFINITY; 2];
    let mut palms: HashMap<usize, Vec<(Vec3, Vec3)>> = HashMap::new();
    let mut balls: Vec<(usize, usize)> = Vec::new();
    // how thick the forearm is at the elbow and at the wrist
    let mut arms: [[Vec<f32>; 2]; 2] = Default::default();
    for (number, side) in ["l", "r"].into_iter().enumerate() {
        let pair = |a: &str, b: &str| Some((theirs(&format!("bip01 {side} {a}"))?, own(&format!("bip01 {side} {b}"))?));
        let none = || "This body has no arms with hands and fingers that move, so no hands can be made from it.".to_owned();
        let (upper, fore, palm) = (pair("upperarm", "clavicle"), pair("forearm", "upperarm"), pair("hand", "forearm"));
        let (upper, fore, palm) = (upper.ok_or_else(none)?, fore.ok_or_else(none)?, palm.ok_or_else(none)?);
        // the joints of each finger, as many as there are
        let fingers: Vec<Vec<(usize, usize)>> = (0..5)
            .filter_map(|n| {
                let middle = pair(&format!("finger{n}1"), &format!("finger{n}"));
                let first = theirs(&format!("bip01 {side} finger{n}"))?;
                let root = joints[own(&format!("bip01 {side} finger{n}"))?].parent?;
                Some([Some((first, root)), middle, pair(&format!("finger{n}2"), &format!("finger{n}1"))].into_iter().map_while(|p| p).collect())
            })
            .collect();
        // the thumb is another thing: its root is further out in the game's hands than in any body
        let knuckles: Vec<&Vec<(usize, usize)>> = fingers.iter().filter(|f| !names[f[0].0].as_deref().is_some_and(|n| n.ends_with("finger0"))).collect();
        if knuckles.len() < 2 {
            return Err(none());
        }
        let limb = |a: (usize, usize), b: (usize, usize)| (source.bones[b.0].at - source.bones[a.0].at, joints[b.1].at - joints[a.1].at);
        let (a, b): (Vec<Vec3>, Vec<Vec3>) = std::iter::once((Vec3::ZERO, Vec3::ZERO)).chain(knuckles.iter().map(|f| limb(palm, f[0]))).unzip();
        let long = |v: &[Vec3]| v.iter().map(|v| v.length()).sum::<f32>();
        let size = (long(&b) / long(&a).max(1e-3)).clamp(0.02, 100.0);
        let held = turned_onto(&a, &b).ok_or_else(none)?;
        let mut go = |at: (usize, usize), sized: Vec3, like: Mat3, next: Option<(Vec3, Vec3)>| {
            let next = next.filter(|(a, b)| a.length() > 1e-3 && b.length() > 1e-3);
            let turn = next.map_or(like, |(a, b)| Mat3::from_quat(Quat::from_rotation_arc((like * a).normalize(), b.normalize())) * like);
            let held = Affine3A::from_mat3_translation(turn, joints[at.1].at - turn * sized);
            ways.push(Way { from: at.0, to: at.1, joint: source.bones[at.0].at, sized, size, next: next.map(|(a, b)| (a.normalize(), a.length(), b.length() / a.length())), held, side: number, limb: None, over: 1.0, thick: None, pulls: Vec::new() });
            turn
        };
        // as long as in the hands, in the direction it has here
        let after = |at: Vec3, (a, b): (Vec3, Vec3)| at + a.normalize_or_zero() * b.length();
        let shoulder = source.bones[upper.0].at;
        let elbow = after(shoulder, limb(upper, fore));
        let wrist = after(elbow, limb(fore, palm));
        go(palm, wrist, held, None);
        // from the hand upwards: an arm that turns otherwise than its hand is wrung at the wrist
        let turn = go(fore, elbow, held, Some(limb(fore, palm)));
        go(upper, shoulder, turn, Some(limb(upper, fore)));
        for v in hands.triangles().flatten() {
            for (n, (a, b)) in [(upper, fore), (fore, palm)].into_iter().enumerate() {
                let own = |i: usize| mine.iter().position(|m| m.name.eq_ignore_ascii_case(&joints[i].name));
                let (Some(from), Some(to)) = (own(a.1), own(b.1)) else { continue };
                if v.bones[0].1 > 0.0 && usize::from(v.bones[0].0) == from {
                    let (from, to) = (mine[from].at, mine[to].at);
                    let (by, way) = (hands.front * v.at - from, to - from);
                    let far = by.dot(way) / way.length_squared().max(1e-3);
                    ends[number] = ends[number].min(n as f32 + far);
                    if n == 1 {
                        arms[number][usize::from(far > 0.5)].push((by - way * far).length());
                    }
                }
            }
        }
        // the wrist and the middle of the forearm's end stay
        let pulls = fingers.iter().map(|f| limb(palm, f[0])).map(|(here, there)| (wrist + here * size, held.transpose() * there - here * size));
        palms.insert(palm.0, pulls.chain([(wrist, Vec3::ZERO)]).collect::<Vec<_>>());
        balls.extend(fingers.iter().map(|f| f[0].0).find(|f| !knuckles.iter().any(|k| k[0].0 == *f)).map(|thumb| (palm.0, thumb)));
        for finger in &fingers {
            let mut like = held;
            let mut at = wrist + held.transpose() * limb(palm, finger[0]).1;
            for (i, joint) in finger.iter().enumerate() {
                let next = finger.get(i + 1).map(|next| limb(*joint, *next));
                like = go(*joint, at, like, next);
                at = next.map_or(at, |n| after(at, n));
            }
        }
    }

    for (w, pulls) in ways.iter_mut().filter_map(|w| Some((palms.remove(&w.from)?, w)).map(|(p, w)| (w, p))) {
        w.pulls = pulls;
    }
    for w in &mut ways {
        let name = bone_key(&joints[w.to].name);
        let mut usual = |end: usize| {
            let all = &mut arms[w.side][end];
            all.sort_by(f32::total_cmp);
            all.get(all.len() / 2).map(|t| t * LOOSE)
        };
        let [elbow, wrist] = [0, 1].map(&mut usual);
        w.thick = if name.ends_with("upperarm") { elbow.zip(wrist) } else if name.ends_with("clavicle") { elbow.zip(elbow) } else { None };
        w.over = if name.ends_with("upperarm") { CUFF } else { 1.0 };
        w.limb = if name.ends_with("clavicle") { Some(0.0) } else if name.ends_with("upperarm") { Some(1.0) } else { None };
    }

    // ---- which bone of the arm each one belongs to
    let way_of: HashMap<usize, usize> = ways.iter().enumerate().map(|(i, w)| (w.from, i)).collect();
    let known: Vec<Option<usize>> = (0..source.bones.len())
        .map(|mut i| {
            for _ in 0..source.bones.len() {
                if let Some(w) = way_of.get(&i) {
                    return Some(*w);
                }
                i = source.bones[i].parent?;
            }
            None
        })
        .collect();
    let own_bone: Vec<Option<usize>> = joints.iter().map(|j| mine.iter().position(|m| m.name.eq_ignore_ascii_case(&j.name))).collect();
    let balls: Vec<Ball> = balls
        .iter()
        .filter_map(|(palm, thumb)| {
            let (palm, thumb) = (*way_of.get(palm)?, *way_of.get(thumb)?);
            let (hand, root) = (ways[palm].to, ways[thumb].to);
            let within = |mut i: usize, of: usize| loop {
                if i == of {
                    return true;
                }
                match joints[i].parent {
                    Some(p) => i = p,
                    None => return false,
                }
            };
            let mut all: Vec<(Vec3, f32)> = Vec::new();
            for v in open.triangles().flatten().filter(|v| v.bones.iter().any(|b| b.1 > 0.0 && within(b.0.into(), hand))) {
                let at = open.front * v.at;
                if all.iter().all(|a| a.0 != at) {
                    all.push((at, v.bones.iter().filter(|b| b.1 > 0.0 && within(b.0.into(), root)).map(|b| b.1).sum()));
                }
            }
            Some(Ball { palm, thumb, all })
        })
        .collect();
    let lay = |v: &Vertex| -> Option<Vertex> {
        let mut of_arm: Vec<(usize, f32)> = v.bones.iter().filter(|b| b.1 > 0.0).filter_map(|b| Some(((*known.get(usize::from(b.0))?)?, b.1))).collect();
        let sum: f32 = of_arm.iter().map(|b| b.1).sum();
        if sum < 0.5 {
            return None;
        }
        let laid = |of_arm: &[(usize, f32)]| {
            of_arm.iter().fold((Vec3::ZERO, Vec3::ZERO), |(at, normal), (w, share)| {
                let (there, light) = ways[*w].go(v.at, v.normal);
                (at + there * (*share / sum), normal + light * *share)
            })
        };
        let (mut at, mut normal) = laid(&of_arm);
        for ball in &balls {
            let whole: f32 = of_arm.iter().filter(|b| b.0 == ball.palm || b.0 == ball.thumb).map(|b| b.1).sum();
            if whole > 0.0 {
                let moves = ball.moves(ways[ball.palm].held.transform_point3(at));
                of_arm.retain(|b| b.0 != ball.palm && b.0 != ball.thumb);
                of_arm.extend([(ball.palm, whole * (1.0 - moves)), (ball.thumb, whole * moves)].into_iter().filter(|b| b.1 > 0.0));
                (at, normal) = laid(&of_arm);
            }
        }
        // what the game's hands do not have either would hang before the player's eyes
        let most = &ways[of_arm.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0];
        let there = most.limb.zip(most.next).is_none_or(|(n, (along, long, times))| n + (at - most.sized).dot(along) / (long * times) > ends[most.side] - 0.04);
        let bones = shares(of_arm.iter().filter_map(|(w, share)| Some((own_bone[ways[*w].to]? as u16, *share))));
        (there && bones != NO_BONES).then_some(Vertex { at, normal: normal.normalize_or(v.normal), bones, ..*v })
    };
    // what a bone sees of the mesh is the same in all hands, however they were made
    let (turn, back) = (Affine3A::from_mat3(hands.front), Affine3A::from_mat3(open.front.transpose()));
    let held = ways.iter().filter_map(|w| {
        let bone = own_bone[w.to]?;
        let seen = open.model.bones[w.to].from_model * back * w.held;
        Some((bone, turn * hands.model.bones[bone].from_model.inverse() * seen))
    });
    let held = hands.bones_in(&held.collect());
    let mut out = Source { objects: source.objects.clone(), bones: joints_of(&held), ..Source::default() };
    for (material, triangles) in &source.parts {
        let left: Vec<[Vertex; 3]> = triangles.iter().filter_map(|t| Some([lay(&t[0])?, lay(&t[1])?, lay(&t[2])?])).collect();
        if !left.is_empty() {
            out.materials.push(source.materials[*material].clone());
            out.parts.push((out.materials.len() - 1, left));
        }
    }
    if out.triangles() < 20 {
        return Err("The arms of this body do not hang on its bones, so no hands can be made from it.".into());
    }
    Ok((out, held))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Hold, Hung, find_compiler, import_body};

    /// `BCK_GAME`: a game folder with its SDK whose `Bin` may be written to.
    #[test]
    #[ignore = "needs the game's SDK and writes into BCK_GAME"]
    fn hands_from_every_outfit() {
        let root = crate::playground();
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let compiler = find_compiler(&root).unwrap();
        let all: Vec<String> = vfs.entries().map(|e| e.path.to_ascii_lowercase()).filter(|p| p.starts_with("models/character/pc/") && p.ends_with(".mdl")).collect();
        let one = |path: &String| -> Vec<String> {
            let sex = if path.contains("/female/") { "female" } else { "male" };
            let hands = Body::read(&vfs, &format!("models/hands/{sex}/shared/v_shared_{sex}_hands.mdl"), None).unwrap();
            let body = match Body::read(&vfs, path, None) {
                Ok(b) => b,
                Err(e) => return vec![format!("{path}: {e}")],
            };
            let source = source_of(&body.parcel(&vfs));
            assert!(is_person(&source) && !is_person(&source_of(&hands.parcel(&vfs))));
            let (arms, held) = match arms_of(&vfs, &source, &hands) {
                Ok(a) => a,
                Err(e) => return vec![format!("{path}: {e}")],
            };
            let fitted = held.fit(&vfs, &arms, &held.best_hold(&arms));
            // where they are before the player's eyes, beside the game's own
            let seen = |b: &Body, v: &Vertex| hands.front * b.standing(v).0;
            let around = |b: &Body, all: Vec<Vertex>| all.iter().map(|v| seen(b, v)).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)));
            let (lo, hi) = around(&held, fitted.shown.iter().flat_map(|p| &p.1).flatten().copied().collect());
            let (low, high) = around(&hands, hands.triangles().flatten().collect());
            let off = (lo - low).abs().max((hi - high).abs());
            println!("{path}: {} triangles, {off:.1} beyond the old ones, {:?}", arms.triangles(), fitted.hung);
            let stem = path.rsplit('/').next().unwrap().trim_end_matches(".mdl");
            let made = import_body(&vfs, &compiler, &arms, &held, &Hold::default(), &format!("hands/bck_test/{stem}"), false, "zz_bck_arms");
            let mut bad = Vec::new();
            if held.best_hold(&arms) != Hold::default() || fitted.hung != Hung::File || off.max_element() > 6.0 {
                bad.push(format!("{path}: {off:.1} {:?} {:?}", fitted.hung, held.best_hold(&arms)));
            }
            bad.extend(made.err().map(|e| format!("{path}: {e}")));
            bad
        };
        let bad: Vec<String> = bck_project::assets::parallel(&all, one).into_iter().flatten().collect();
        let _ = std::fs::remove_dir_all(root.join("Bin/loader/blse/mods/zz_bck_arms"));
        assert!(all.len() > 40 && bad.is_empty(), "{}", bad.join("\n"));
    }
}
