//! Poses from `.mdl` files (v2531): the skeleton, the animations by name, and how a model stands
//! in the first moment of one. Characters keep their animations in shared files they include.

use glam::{Affine3A, Mat3A, Quat, Vec3};

use crate::mdl::{MdlError, read_cstr, read_f32, read_i32};

const BONE: usize = 0xA0;
const SEQUENCE: usize = 0x2FC;
const ANIMATION: usize = 72;
const CHANNELS: usize = 32;
const INCLUDE: usize = 0x74;
/// The sequence is added on top of another one and means nothing alone.
const DELTA: i32 = 4;

#[derive(Debug, Clone)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub position: Vec3,
    pub rotation: Quat,
    /// From the model's space to the bone's, as the mesh was made.
    pub from_model: Affine3A,
    /// Animations turn it from the whole model, not from its parent: the chest stays level while
    /// the hips move.
    turns_with_model: bool,
}

impl Bone {
    /// A bone that stands somewhere in the space of its model.
    pub fn placed(name: &str, parent: Option<usize>, place: Affine3A) -> Self {
        Self { name: name.to_owned(), parent, position: Vec3::ZERO, rotation: Quat::IDENTITY, from_model: place.inverse(), turns_with_model: false }
    }
}

#[derive(Debug, Clone)]
struct Sequence {
    name: String,
    activity: String,
    flags: i32,
    animation: usize,
}

/// The animations of one `.mdl` file.
#[derive(Debug)]
pub struct AnimFile {
    pub bones: Vec<Bone>,
    /// Other `.mdl` files whose animations this one uses too.
    pub includes: Vec<String>,
    sequences: Vec<Sequence>,
    data: Vec<u8>,
}

/// The start of row `i` of a table the header points to, if the whole row is in the file.
fn row(data: &[u8], table: usize, i: usize, size: usize) -> Option<usize> {
    let at = table.checked_add(i.checked_mul(size)?)?;
    (at.checked_add(size)? <= data.len()).then_some(at)
}

/// A count and an offset from the header.
fn table(data: &[u8], at: usize) -> (usize, usize) {
    let read = |o| usize::try_from(read_i32(data, o)).unwrap_or(0);
    (read(at), read(at + 4))
}

/// A text a field points to, counted from the start of its row.
fn text_at(data: &[u8], row: usize, field: usize) -> String {
    let at = row as i64 + i64::from(read_i32(data, row + field));
    usize::try_from(at).ok().and_then(|at| read_cstr(data, at)).unwrap_or_default()
}

fn vec3(data: &[u8], at: usize) -> Vec3 {
    Vec3::new(read_f32(data, at), read_f32(data, at + 4), read_f32(data, at + 8))
}

fn quat(v: [f32; 4]) -> Quat {
    let q = Quat::from_array(v);
    if q.is_finite() && q.length_squared() > 1e-6 { q.normalize() } else { Quat::IDENTITY }
}

pub(crate) fn read_bones(data: &[u8]) -> Vec<Bone> {
    let (count, at) = table(data, 0xF0);
    (0..count)
        .map_while(|i| row(data, at, i, BONE))
        .enumerate()
        .map(|(i, o)| {
            let m = |k: usize| read_f32(data, o + 0x58 + k * 4);
            let column = |k: usize| Vec3::new(m(k), m(k + 4), m(k + 8));
            Bone {
                name: text_at(data, o, 0),
                parent: usize::try_from(read_i32(data, o + 4)).ok().filter(|p| *p < i),
                position: vec3(data, o + 0x20),
                rotation: quat([0, 4, 8, 12].map(|k| read_f32(data, o + 0x2C + k))),
                from_model: Affine3A::from_cols(column(0).into(), column(1).into(), column(2).into(), column(3).into()),
                turns_with_model: read_i32(data, o + 0x88) & 2 != 0,
            }
        })
        .collect()
}

impl AnimFile {
    pub fn parse(data: Vec<u8>) -> Result<Self, MdlError> {
        if data.len() < 0x19C {
            return Err(MdlError::TooSmall(data.len()));
        }
        if !data.starts_with(b"IDST") {
            return Err(MdlError::InvalidMagic);
        }
        let version = read_i32(&data, 4);
        if version != 2531 {
            return Err(MdlError::UnsupportedVersion(version as u32));
        }
        let (count, at) = table(&data, 0x110);
        let sequences = (0..count)
            .map_while(|i| row(&data, at, i, SEQUENCE))
            .map(|o| Sequence {
                name: text_at(&data, o, 0),
                activity: text_at(&data, o, 4),
                flags: read_i32(&data, o + 8),
                animation: usize::from(u16::from_le_bytes([data[o + 56], data[o + 57]])),
            })
            .collect();
        let (count, at) = table(&data, 0x194);
        let includes = (0..count)
            .map_while(|i| row(&data, at, i, INCLUDE))
            .map(|o| text_at(&data, o, 0))
            .filter(|p| !p.is_empty())
            .collect();
        Ok(Self { bones: read_bones(&data), includes, sequences, data })
    }

    /// The sequence with this name, or the first that does this activity (`ACT_IDLE`).
    pub fn find(&self, wanted: &str) -> Option<usize> {
        self.sequences
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(wanted))
            .or_else(|| self.sequences.iter().position(|s| s.activity.eq_ignore_ascii_case(wanted)))
            .filter(|&i| self.sequences[i].flags & DELTA == 0)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.sequences.iter().map(|s| s.name.as_str())
    }

    /// Where a bone is from its parent in the first moment of a sequence.
    fn first_frame(&self, sequence: usize, bone: usize) -> Option<(Vec3, Quat)> {
        let data = &self.data;
        let (count, at) = table(data, 0x108);
        let animation = self.sequences.get(sequence)?.animation;
        let animation = row(data, at, animation, ANIMATION).filter(|_| animation < count)?;
        let channels = animation.checked_add_signed(read_i32(data, animation + 48) as isize)?;
        let channels = row(data, channels, bone, CHANNELS)?;
        if read_f32(data, channels) <= 0.0 {
            return None; // this animation leaves the bone alone
        }
        let rest = row(data, table(data, 0xF0).1, bone, BONE)?;
        let value = |k: usize| {
            let base = read_f32(data, rest + 0x20 + k * 4);
            let offset = usize::try_from(read_i32(data, channels + 4 + k * 4)).unwrap_or(0);
            // a run starts with how many values it has, then the values
            let raw = (offset > 0).then(|| data.get(channels + offset + 2..channels + offset + 4)).flatten();
            let Some(raw) = raw else { return base };
            let moved = f32::from(i16::from_le_bytes([raw[0], raw[1]])) * read_f32(data, rest + 0x3C + k * 4);
            // places are counted from the resting one, turns are whole
            if k < 3 { base + moved } else { moved }
        };
        Some((Vec3::new(value(0), value(1), value(2)), quat([value(3), value(4), value(5), value(6)])))
    }

    /// Moves each bone of a model from how its mesh was made to how it stands when `sequence` starts.
    /// Bones are matched by name; those the animation does not know keep their place on their parent.
    pub fn pose(&self, sequence: usize, model: &[Bone]) -> Vec<Affine3A> {
        let mut placed: Vec<Affine3A> = Vec::with_capacity(model.len());
        for bone in model {
            let here = self.bones.iter().position(|b| b.name.eq_ignore_ascii_case(&bone.name));
            let frame = here.and_then(|i| Some((self.first_frame(sequence, i)?, self.bones[i].turns_with_model)));
            let ((position, rotation), whole) = frame.unwrap_or(((bone.position, bone.rotation), false));
            let mut place = Affine3A::from_rotation_translation(rotation, position);
            if let Some(parent) = bone.parent {
                place = placed[parent] * place;
                if whole {
                    place.matrix3 = Mat3A::from_quat(rotation);
                }
            }
            placed.push(place);
        }
        placed.iter().zip(model).map(|(p, b)| *p * b.from_model).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two bones, a body and an arm on it, and one animation that lifts the body and turns the arm.
    fn file(arm_flags: i32) -> Vec<u8> {
        let mut d = vec![0u8; 0x19C];
        d[..4].copy_from_slice(b"IDST");
        let put = |d: &mut Vec<u8>, at: usize, v: i32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let float = |d: &mut Vec<u8>, at: usize, v: f32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let grow = |d: &mut Vec<u8>, n: usize| {
            let at = d.len();
            d.resize(at + n, 0);
            at
        };
        put(&mut d, 4, 2531);

        let bones = grow(&mut d, BONE * 2);
        put(&mut d, 0xF0, 2);
        put(&mut d, 0xF4, bones as i32);
        for (i, (name, up)) in [("Body\0", 40.0), ("Arm\0", 10.0)].iter().enumerate() {
            let o = bones + i * BONE;
            let text = d.len();
            d.extend_from_slice(name.as_bytes());
            put(&mut d, o, (text - o) as i32);
            put(&mut d, o + 4, i as i32 - 1);
            float(&mut d, o + 0x28, *up); // z
            float(&mut d, o + 0x38, 1.0); // no turn
            for k in 0..3 {
                float(&mut d, o + 0x3C + k * 4, 0.5);
            }
            for k in 3..7 {
                float(&mut d, o + 0x3C + k * 4, 1.0 / 32767.0);
            }
            for k in 0..3 {
                float(&mut d, o + 0x58 + k * 20, 1.0);
            }
            float(&mut d, o + 0x58 + 44, if i == 0 { -40.0 } else { -50.0 });
        }
        put(&mut d, bones + BONE + 0x88, arm_flags);

        let animation = grow(&mut d, ANIMATION);
        put(&mut d, 0x108, 1);
        put(&mut d, 0x10C, animation as i32);
        let channels = grow(&mut d, CHANNELS * 2);
        put(&mut d, animation + 48, (channels - animation) as i32);
        let mut value = |bone: usize, channel: usize, v: i16| {
            let row = channels + bone * CHANNELS;
            float(&mut d, row, 1.0);
            let at = d.len();
            put(&mut d, row + 4 + channel * 4, (at - row) as i32);
            d.extend_from_slice(&[1, 30]);
            d.extend_from_slice(&v.to_le_bytes());
        };
        value(0, 2, 4); // the body 4 * 0.5 higher
        value(0, 5, 23170); // and a quarter turn to the left
        value(0, 6, 23170);
        value(1, 5, 23170); // so does the arm
        value(1, 6, 23170);

        let sequence = grow(&mut d, SEQUENCE);
        put(&mut d, 0x110, 1);
        put(&mut d, 0x114, sequence as i32);
        let text = d.len();
        d.extend_from_slice(b"Stance_Neutral_Idle_1\0ACT_IDLE\0");
        put(&mut d, sequence, (text - sequence) as i32);
        put(&mut d, sequence + 4, (text + 22 - sequence) as i32);
        d
    }

    #[test]
    fn a_model_takes_the_pose_an_animation_starts_with() {
        let anim = AnimFile::parse(file(0)).unwrap();
        assert_eq!(anim.find("stance_neutral_idle_1"), Some(0));
        assert_eq!(anim.find("ACT_IDLE"), Some(0));
        assert_eq!(anim.find("dance"), None);

        let pose = anim.pose(0, &anim.bones);
        let near = |a: Vec3, b: Vec3| assert!(a.abs_diff_eq(b, 0.01), "{a} is not {b}");
        // the body is made at height 40, the arm at 50; both start 2 higher
        near(pose[0].transform_point3(Vec3::new(5.0, 0.0, 40.0)), Vec3::new(0.0, 5.0, 42.0));
        // the arm turns with the body and once more by itself
        near(pose[1].transform_point3(Vec3::new(5.0, 0.0, 50.0)), Vec3::new(-5.0, 0.0, 52.0));

        // a bone that turns with the whole model does not add the body's turn
        let level = AnimFile::parse(file(2)).unwrap();
        let pose = level.pose(0, &level.bones);
        near(pose[1].transform_point3(Vec3::new(5.0, 0.0, 50.0)), Vec3::new(0.0, 5.0, 52.0));
    }

    #[test]
    fn bones_an_animation_does_not_know_stay_on_their_parent() {
        let anim = AnimFile::parse(file(0)).unwrap();
        let mut model = anim.bones.clone();
        model[1].name = "Tail".into();
        let pose = anim.pose(0, &model);
        let at = pose[1].transform_point3(Vec3::new(5.0, 0.0, 50.0));
        assert!(at.abs_diff_eq(Vec3::new(0.0, 5.0, 52.0), 0.01), "{at}");
    }

    #[test]
    fn a_broken_file_is_no_trouble() {
        let whole = file(0);
        for cut in (0..whole.len()).step_by(7) {
            if let Ok(a) = AnimFile::parse(whole[..cut].to_vec()) {
                a.pose(0, &a.bones);
            }
        }
        let mut odd = whole;
        for at in (0x19C..odd.len()).step_by(4) {
            odd[at] = 0xFF;
        }
        let a = AnimFile::parse(odd).unwrap();
        a.pose(0, &a.bones);
    }
}
