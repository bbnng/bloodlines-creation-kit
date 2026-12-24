//! Facial movements, as the game keeps them: for each one the points it moves, how far, and how
//! their light changes. Reading those of a face and giving them to another one.

use std::collections::HashMap;
use std::f32::consts::PI;

use glam::Vec3;

use crate::join::{Part, u16_at, u32_at};

/// How many directions there are at each height, from straight down to straight up.
const RINGS: [u16; 33] = [1, 8, 16, 20, 28, 32, 40, 44, 52, 56, 60, 68, 72, 76, 84, 88, 92, 96, 100, 104, 108, 112, 116, 116, 120, 124, 124, 124, 128, 128, 128, 128, 128];
const ROW: usize = 32;
/// The table of directions counts in bytes.
const DIRECTION: usize = 12;

/// The directions that packed movements are made of.
pub struct Directions(Vec<Vec3>);

impl Directions {
    pub fn new() -> Self {
        let rings = (0..=64usize).flat_map(|i| {
            let count = RINGS[i.min(64 - i)];
            let (out, down) = (i as f32 * PI / 64.0).sin_cos();
            (0..count).map(move |k| {
                let (y, x) = (f32::from(k) * 2.0 * PI / f32::from(count)).sin_cos();
                Vec3::new(x * out, y * out, -down)
            })
        });
        Self(rings.collect())
    }

    fn at(&self, place: usize) -> Vec3 {
        self.0.get(place / DIRECTION).copied().unwrap_or(Vec3::ZERO)
    }

    /// Where the nearest one stands.
    fn find(&self, v: Vec3) -> usize {
        let ring = ((-v.z.clamp(-1.0, 1.0)).acos() / PI * 64.0).round() as usize;
        let before: usize = (0..ring).map(|i| usize::from(RINGS[i.min(64 - i)])).sum();
        let count = usize::from(RINGS[ring.min(64 - ring)]);
        let turn = v.y.atan2(v.x).rem_euclid(2.0 * PI) / (2.0 * PI);
        (before + (turn * count as f32).round() as usize % count) * DIRECTION
    }
}

/// One movement of a part.
#[derive(Debug, Clone)]
pub struct Move {
    /// Its number in the character's list of movements.
    pub what: usize,
    /// From which strength on it begins, is whole, and ends.
    pub ramp: [f32; 4],
    /// For each point how far it goes, and how its direction changes.
    pub points: HashMap<u16, (Vec3, Vec3)>,
}

impl Move {
    fn key(&self) -> (usize, [u32; 4]) {
        (self.what, self.ramp.map(f32::to_bits))
    }
}

/// The movements of a part of a character.
pub fn moves_of(mdl: &[u8], part: &Part, directions: &Directions) -> Option<Vec<Move>> {
    let float = |at: usize| u32_at(mdl, at).map(|v| f32::from_bits(v as u32));
    let table = part.row() + u32_at(mdl, part.row() + 20)?;
    let one = |i: usize| {
        let row = table + i * ROW;
        let ramp = [float(row + 4)?, float(row + 8)?, float(row + 12)?, float(row + 16)?];
        let (count, first, packed) = (u16_at(mdl, row + 20)?, row + u32_at(mdl, row + 24)?, u16_at(mdl, row + 28)? != 0);
        let points = (0..count).map(|n| {
            let length = |at: usize| mdl.get(at).map(|b| f32::from(*b) / 255.0);
            if packed {
                let at = first + n * 8;
                let (way, light) = (directions.at(u16_at(mdl, at + 2)?), directions.at(u16_at(mdl, at + 4)?));
                return Some((u16_at(mdl, at)? as u16, (way * length(at + 6)? * 8.0, light * length(at + 7)? * 2.0)));
            }
            let at = first + n * 20;
            let way = Vec3::new(float(at + 4)?, float(at + 8)?, float(at + 12)?);
            Some((u16_at(mdl, at)? as u16, (way, directions.at(u16_at(mdl, at + 16)?) * length(at + 18)? * 2.0)))
        });
        Some(Move { what: u32_at(mdl, row)?, ramp, points: points.collect::<Option<_>>()? })
    };
    (0..part.flexes).map(one).collect()
}

/// Movements that belong together in all parts, put into one list.
pub fn gathered(all: Vec<Move>) -> Vec<Move> {
    let mut out: Vec<Move> = Vec::new();
    for m in all.into_iter().filter(|m| !m.points.is_empty()) {
        match out.iter_mut().find(|o| o.key() == m.key()) {
            Some(o) => o.points.extend(m.points),
            None => out.push(m),
        }
    }
    out
}

/// The bytes of a list of movements.
pub fn written(moves: &[Move], directions: &Directions) -> Vec<u8> {
    let mut out = vec![0u8; moves.len() * ROW];
    for (i, m) in moves.iter().enumerate() {
        let (row, first) = (i * ROW, out.len());
        let mut fields = vec![m.what as u32];
        fields.extend(m.ramp.map(f32::to_bits));
        fields.extend([m.points.len() as u32, (first - row) as u32, 0]);
        out[row..row + ROW].copy_from_slice(&fields.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>());
        let mut points: Vec<_> = m.points.iter().collect();
        points.sort_by_key(|p| *p.0);
        for (point, (way, light)) in points {
            out.extend(u32::from(*point).to_le_bytes());
            out.extend(way.to_array().iter().flat_map(|f| f.to_le_bytes()));
            let length = (light.length() * 127.5).round().min(255.0);
            let place = if length > 0.0 { directions.find(light.normalize()) } else { 0 };
            out.extend((place as u16).to_le_bytes());
            out.extend([length as u8, 0]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_are_those_of_the_game() {
        let d = Directions::new();
        assert_eq!(d.0.len(), 5314);
        let near = |i: usize, v: [f32; 3]| d.0[i].distance(v.into()) < 1e-6;
        assert!(near(0, [0.0, 0.0, -1.0]) && near(2, [0.034_696_08, 0.034_696_08, -0.998_795_45]) && near(257, [-0.095_139_96, 0.416_835_4, -0.903_989_3]));
        for i in (0..5314).step_by(97) {
            assert_eq!(d.find(d.0[i]), i * DIRECTION, "{i}");
        }
    }

    #[test]
    fn movements_come_back() {
        let d = Directions::new();
        let m = Move { what: 7, ramp: [0.0, 1.0, 10.0, 11.0], points: HashMap::from([(3, (Vec3::new(0.1, -0.5, 2.0), Vec3::new(0.0, 0.6, 0.0))), (900, (Vec3::X, Vec3::ZERO))]) };
        let bytes = written(&[m.clone(), Move { what: 9, ..m.clone() }], &d);
        assert_eq!(bytes.len(), 2 * ROW + 4 * 20);
        assert_eq!((u32_at(&bytes, ROW), u16_at(&bytes, 20), u32_at(&bytes, 24), u32_at(&bytes, ROW + 24)), (Some(9), Some(2), Some(64), Some(72)));
        // what it finds in a part is what was written
        let mut mdl = vec![0u8; 60];
        mdl[20..24].copy_from_slice(&60u32.to_le_bytes());
        mdl.extend(&bytes);
        let back = moves_of(&mdl, &Part::with_moves(0, 2), &d).unwrap();
        assert_eq!((back.len(), back[1].what, back[0].points[&900]), (2, 9, (Vec3::X, Vec3::ZERO)));
        let (way, light) = back[0].points[&3];
        assert!(way == Vec3::new(0.1, -0.5, 2.0) && light.distance(Vec3::new(0.0, 0.6, 0.0)) < 0.01, "{light}");
    }
}
