//! Vampire: The Masquerade – Bloodlines BSP (VBSP v17) parser, Entity Lump reader,
//! material-batched world geometry builder, and Lump 8 RGBExp32 lightmap atlas packer.
//!
//! VTMB uses Troika's 2004 Source branch (VBSP version 17), where `dface_t` is 104 bytes:
//! - `0..32`: `m_AvgLightColor[8]`
//! - `32..34`: `planenum: u16`
//! - `34`: `side: u8`, `35`: `onNode: u8`
//! - `36..40`: `firstedge: i32`
//! - `40..42`: `numedges: i16`
//! - `42..44`: `texinfo: i16`
//! - `44..46`: `dispinfo: i16`
//! - `48`: `styles[0]` (8 style bytes at `48..56`)
//! - `72..76`: `lightofs: i32` (byte offset into Lump 8 `LUMP_LIGHTING`, `-1` if unlit)
//! - `76..80`: `area: f32`
//! - `80..88`: `m_LightmapTextureMinsInLuxels[2]: [i32; 2]`
//! - `88..96`: `m_LightmapTextureSizeInLuxels[2]: [i32; 2]`
//! - `96..100`: `origFace: i32`
//! - `100..104`: `smoothingGroups: u32`


use glam::{Vec2, Vec3};
use thiserror::Error;

const HEADER_LUMPS: usize = 64;
const LUMP_ENTITIES: usize = 0;
const LUMP_PLANES: usize = 1;
const LUMP_TEXDATA: usize = 2;
const LUMP_VERTEXES: usize = 3;
const LUMP_TEXINFO: usize = 6;
const LUMP_FACES: usize = 7;
const LUMP_LIGHTING: usize = 8;
const LUMP_EDGES: usize = 12;
const LUMP_SURFEDGES: usize = 13;
const LUMP_MODELS: usize = 14;
const LUMP_DISPINFO: usize = 26;
const LUMP_DISP_VERTS: usize = 33;
const LUMP_GAME_LUMP: usize = 35;
const LUMP_TEXDATA_STRING_DATA: usize = 43;
const LUMP_TEXDATA_STRING_TABLE: usize = 44;

const DFACE_V17_SIZE: usize = 104;
const DPLANE_SIZE: usize = 20;
const DTEXDATA_SIZE: usize = 32;
const DTEXINFO_SIZE: usize = 72;

#[derive(Debug, Error)]
pub enum BspError {
    #[error("BSP file too small ({0} bytes)")]
    TooSmall(usize),
    #[error("invalid BSP magic (expected `VBSP`)")]
    InvalidMagic,
    #[error("unsupported BSP version {0} (expected 17 for VTMB)")]
    UnsupportedVersion(i32),
    #[error("lump {lump} range {offset}..+{length} out of bounds (file size {file_len})")]
    LumpOutOfBounds {
        lump: usize,
        offset: usize,
        length: usize,
        file_len: usize,
    },
}

#[derive(Debug, Clone, Copy)]
struct LumpDir {
    offset: usize,
    length: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct BspPlane {
    pub normal: Vec3,
    pub dist: f32,
}

#[derive(Debug, Clone)]
pub struct BspTexData {
    pub reflectivity: [f32; 3],
    pub material_name: String,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy)]
pub struct BspTexInfo {
    pub texture_vecs: [[f32; 4]; 2],
    pub lightmap_vecs: [[f32; 4]; 2],
    pub flags: i32,
    pub texdata: i32,
}

#[derive(Debug, Clone, Copy)]
pub struct BspFace {
    pub planenum: u16,
    pub side: u8,
    pub firstedge: i32,
    pub numedges: i16,
    pub texinfo: i16,
    pub dispinfo: i16,
    pub style0: u8,
    pub lightofs: i32,
    pub lightmap_mins: [i32; 2],
    pub lightmap_size: [i32; 2],
}

/// A parsed Source entity block from Lump 0 (`{ "key" "value" ... }`).
#[derive(Debug, Clone, Default)]
pub struct BspEntity {
    pub properties: Vec<(String, String)>,
}

impl crate::blse_patch::HasKeyValues for BspEntity {
    fn key_values(&self) -> &crate::blse_patch::KeyValues {
        &self.properties
    }
    fn key_values_mut(&mut self) -> &mut crate::blse_patch::KeyValues {
        &mut self.properties
    }
}

impl BspEntity {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.properties
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    pub fn classname(&self) -> &str {
        self.get("classname").unwrap_or("unknown")
    }

    pub fn targetname(&self) -> Option<&str> {
        self.get("targetname")
    }

    pub fn origin_source(&self) -> Option<Vec3> {
        parse_vec3(self.get("origin")?)
    }

    pub fn angles_deg(&self) -> Vec3 {
        self.get("angles").and_then(parse_vec3).unwrap_or(Vec3::ZERO)
    }
}

/// Triangulated world vertex ready for GPU upload (in editor Y-up coordinates).
#[derive(Debug, Clone, Copy)]
pub struct BspWorldVertex {
    pub pos: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
    pub lm_uv: Vec2,
    pub color: [f32; 3],
    /// How much of the material's second texture shows, 0 to 1.
    pub second: f32,
}

/// Draw range for all world triangles sharing one VTMB material.
#[derive(Debug, Clone)]
pub struct BspMaterialBatch {
    pub material_name: String,
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub fallback_color: [f32; 3],
    /// A tool surface (trigger, clip): never visible in the game.
    pub tool: bool,
}

/// Packed RGBA8 lightmap atlas built from Lump 8 (`ColorRGBExp32` luxels).
#[derive(Debug, Clone)]
pub struct LightmapAtlas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub lit_faces: usize,
}

/// A static prop placement parsed from `LUMP_GAME_LUMP` (`sprp` v4).
#[derive(Debug, Clone)]
pub struct BspStaticProp {
    pub origin_src: Vec3,
    pub angles_deg: Vec3,
    pub model_name: String,
    pub skin: i32,
    pub solid: u8,
    pub flags: u8,
    pub lighting_origin_src: Vec3,
}

/// A parsed VTMB BSP v17 map.
#[derive(Debug, Clone)]
pub struct BspMap {
    pub version: i32,
    pub map_revision: i32,
    pub entities: Vec<BspEntity>,
    pub static_props: Vec<BspStaticProp>,
    pub planes: Vec<BspPlane>,
    pub texdatas: Vec<BspTexData>,
    pub vertices: Vec<Vec3>,
    pub texinfos: Vec<BspTexInfo>,
    pub faces: Vec<BspFace>,
    pub lighting: Vec<u8>,
    pub edges: Vec<[u16; 2]>,
    pub surfedges: Vec<i32>,
    /// Model 0 is the world; the others belong to brush entities (`"model" "*3"`).
    pub models: Vec<BspModel>,
    pub disp_infos: Vec<BspDispInfo>,
    pub disp_verts: Vec<BspDispVert>,
}

/// A brush model: a run of faces. Entities with an `origin` have theirs around that origin.
#[derive(Debug, Clone)]
pub struct BspModel {
    pub mins: Vec3,
    pub maxs: Vec3,
    pub first_face: usize,
    pub face_count: usize,
}

/// Sculpted terrain on one face.
#[derive(Debug, Clone)]
pub struct BspDispInfo {
    pub start: Vec3,
    pub first_vert: usize,
    pub power: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct BspDispVert {
    pub direction: Vec3,
    pub distance: f32,
    /// How much of the material's second texture shows, 0 to 1.
    pub second: f32,
}

/// Reads only the entities of a map file, without the rest of it.
pub fn read_entities(file: &mut (impl std::io::Read + std::io::Seek)) -> std::io::Result<Vec<BspEntity>> {
    let mut head = [0; 16];
    file.read_exact(&mut head)?;
    if &head[..4] != b"VBSP" || read_i32(&head, 4) != 17 {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let place = read_i32(&head, 8 + LUMP_ENTITIES * 16).max(0) as u64;
    let length = read_i32(&head, 12 + LUMP_ENTITIES * 16).max(0) as u64;
    file.seek(std::io::SeekFrom::Start(place))?;
    let mut lump = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, length), &mut lump)?;
    Ok(parse_entity_lump(&crate::text::decode(&lump)))
}

impl BspMap {
    /// Parses raw `.bsp` bytes (VBSP version 17).
    pub fn parse(data: &[u8]) -> Result<Self, BspError> {
        let min_header = 8 + HEADER_LUMPS * 16 + 4;
        if data.len() < min_header {
            return Err(BspError::TooSmall(data.len()));
        }
        if &data[0..4] != b"VBSP" {
            return Err(BspError::InvalidMagic);
        }
        let version = read_i32(data, 4);
        if version != 17 {
            return Err(BspError::UnsupportedVersion(version));
        }

        let mut lumps = [LumpDir { offset: 0, length: 0 }; HEADER_LUMPS];
        for (i, lump) in lumps.iter_mut().enumerate() {
            let base = 8 + i * 16;
            lump.offset = read_i32(data, base).max(0) as usize;
            lump.length = read_i32(data, base + 4).max(0) as usize;
        }
        let map_revision = read_i32(data, 8 + HEADER_LUMPS * 16);

        let lump_slice = |idx: usize| -> Result<&[u8], BspError> {
            let l = lumps[idx];
            let end = l.offset.saturating_add(l.length);
            if end > data.len() {
                return Err(BspError::LumpOutOfBounds {
                    lump: idx,
                    offset: l.offset,
                    length: l.length,
                    file_len: data.len(),
                });
            }
            Ok(&data[l.offset..end])
        };

        // Lump 0: Entities
        let ent_text = crate::text::decode(lump_slice(LUMP_ENTITIES)?);
        let entities = parse_entity_lump(&ent_text);

        // Lump 1: Planes (20 bytes each)
        let planes_raw = lump_slice(LUMP_PLANES)?;
        let mut planes = Vec::with_capacity(planes_raw.len() / DPLANE_SIZE);
        for chunk in planes_raw.chunks_exact(DPLANE_SIZE) {
            planes.push(BspPlane {
                normal: Vec3::new(read_f32(chunk, 0), read_f32(chunk, 4), read_f32(chunk, 8)),
                dist: read_f32(chunk, 12),
            });
        }

        // Lumps 43 & 44: TexData string table
        let string_data = lump_slice(LUMP_TEXDATA_STRING_DATA)?;
        let string_table_raw = lump_slice(LUMP_TEXDATA_STRING_TABLE)?;
        let string_offsets: Vec<usize> = string_table_raw
            .chunks_exact(4)
            .map(|c| read_i32(c, 0).max(0) as usize)
            .collect();

        // Lump 2: TexData (32 bytes each)
        let texdata_raw = lump_slice(LUMP_TEXDATA)?;
        let mut texdatas = Vec::with_capacity(texdata_raw.len() / DTEXDATA_SIZE);
        for chunk in texdata_raw.chunks_exact(DTEXDATA_SIZE) {
            let reflectivity = [read_f32(chunk, 0), read_f32(chunk, 4), read_f32(chunk, 8)];
            let name_id = read_i32(chunk, 12);
            let width = read_i32(chunk, 16);
            let height = read_i32(chunk, 20);
            let material_name = usize::try_from(name_id)
                .ok()
                .and_then(|idx| string_offsets.get(idx).copied())
                .and_then(|off| read_cstr(string_data, off))
                .unwrap_or_default();
            texdatas.push(BspTexData {
                reflectivity,
                material_name,
                width,
                height,
            });
        }

        // Lump 3: Vertices (12 bytes each)
        let verts_raw = lump_slice(LUMP_VERTEXES)?;
        let mut vertices = Vec::with_capacity(verts_raw.len() / 12);
        for chunk in verts_raw.chunks_exact(12) {
            vertices.push(Vec3::new(
                read_f32(chunk, 0),
                read_f32(chunk, 4),
                read_f32(chunk, 8),
            ));
        }

        // Lump 6: TexInfo (72 bytes each)
        let texinfo_raw = lump_slice(LUMP_TEXINFO)?;
        let mut texinfos = Vec::with_capacity(texinfo_raw.len() / DTEXINFO_SIZE);
        for chunk in texinfo_raw.chunks_exact(DTEXINFO_SIZE) {
            let s = [
                read_f32(chunk, 0),
                read_f32(chunk, 4),
                read_f32(chunk, 8),
                read_f32(chunk, 12),
            ];
            let t = [
                read_f32(chunk, 16),
                read_f32(chunk, 20),
                read_f32(chunk, 24),
                read_f32(chunk, 28),
            ];
            let ls = [
                read_f32(chunk, 32),
                read_f32(chunk, 36),
                read_f32(chunk, 40),
                read_f32(chunk, 44),
            ];
            let lt = [
                read_f32(chunk, 48),
                read_f32(chunk, 52),
                read_f32(chunk, 56),
                read_f32(chunk, 60),
            ];
            let flags = read_i32(chunk, 64);
            let texdata = read_i32(chunk, 68);
            texinfos.push(BspTexInfo {
                texture_vecs: [s, t],
                lightmap_vecs: [ls, lt],
                flags,
                texdata,
            });
        }

        // Lump 7: Faces (VTMB BSP v17: 104 bytes each)
        let faces_raw = lump_slice(LUMP_FACES)?;
        let mut faces = Vec::with_capacity(faces_raw.len() / DFACE_V17_SIZE);
        for chunk in faces_raw.chunks_exact(DFACE_V17_SIZE) {
            faces.push(BspFace {
                planenum: read_u16(chunk, 32),
                side: chunk[34],
                firstedge: read_i32(chunk, 36),
                numedges: read_i16(chunk, 40),
                texinfo: read_i16(chunk, 42),
                dispinfo: read_i16(chunk, 44),
                style0: chunk[48],
                lightofs: read_i32(chunk, 72),
                lightmap_mins: [read_i32(chunk, 80), read_i32(chunk, 84)],
                lightmap_size: [read_i32(chunk, 88), read_i32(chunk, 92)],
            });
        }

        // Lump 8: Lighting (ColorRGBExp32 luxels)
        let lighting = lump_slice(LUMP_LIGHTING)?.to_vec();

        // Lump 12: Edges (4 bytes each: [u16; 2])
        let edges_raw = lump_slice(LUMP_EDGES)?;
        let mut edges = Vec::with_capacity(edges_raw.len() / 4);
        for chunk in edges_raw.chunks_exact(4) {
            edges.push([read_u16(chunk, 0), read_u16(chunk, 2)]);
        }

        // Lump 13: SurfEdges (4 bytes each: i32)
        let surfedges_raw = lump_slice(LUMP_SURFEDGES)?;
        let mut surfedges = Vec::with_capacity(surfedges_raw.len() / 4);
        for chunk in surfedges_raw.chunks_exact(4) {
            surfedges.push(read_i32(chunk, 0));
        }

        let mut models: Vec<BspModel> = lump_slice(LUMP_MODELS)?
            .chunks_exact(48)
            .map(|c| BspModel {
                mins: read_vec3(c, 0),
                maxs: read_vec3(c, 12),
                first_face: read_i32(c, 40).max(0) as usize,
                face_count: read_i32(c, 44).max(0) as usize,
            })
            .collect();
        if models.is_empty() {
            models.push(BspModel {
                mins: Vec3::ZERO,
                maxs: Vec3::ZERO,
                first_face: 0,
                face_count: faces.len(),
            });
        }
        let disp_infos = lump_slice(LUMP_DISPINFO)?
            .chunks_exact(176)
            .map(|c| BspDispInfo {
                start: read_vec3(c, 0),
                first_vert: read_i32(c, 12).max(0) as usize,
                power: read_i32(c, 20).clamp(0, 4) as u32,
            })
            .collect();
        let disp_verts = lump_slice(LUMP_DISP_VERTS)?
            .chunks_exact(20)
            .map(|c| BspDispVert {
                direction: read_vec3(c, 0),
                distance: read_f32(c, 12),
                second: (read_f32(c, 16) / 255.0).clamp(0.0, 1.0),
            })
            .collect();

        // Lump 35: Game Lump (`sprp` static props)
        let static_props = parse_static_props(data, lumps[LUMP_GAME_LUMP]);

        Ok(Self {
            version,
            map_revision,
            entities,
            static_props,
            planes,
            texdatas,
            vertices,
            texinfos,
            faces,
            lighting,
            edges,
            surfedges,
            models,
            disp_infos,
            disp_verts,
        })
    }
}

/// Packs Lump 8 (`ColorRGBExp32`) face lightmaps into a power-of-two RGBA8 shelf atlas
/// with 1px clamped borders to eliminate bilinear filtering bleed between faces.
pub(crate) fn pack_lightmap_atlas(
    faces: &[BspFace],
    lighting: &[u8],
) -> (LightmapAtlas, Vec<Option<[u32; 4]>>) {
    let mut rects: Vec<Option<[u32; 4]>> = vec![None; faces.len()];

    // Collect valid lit faces and their luxel dimensions (size + 1).
    let mut items: Vec<(usize, u32, u32, usize)> = Vec::new();
    let mut total_area: u64 = 16; // 4x4 neutral patch
    for (idx, face) in faces.iter().enumerate() {
        if face.lightofs < 0 || face.style0 == 255 {
            continue;
        }
        let lw = face.lightmap_size[0] + 1;
        let lh = face.lightmap_size[1] + 1;
        if lw <= 0 || lh <= 0 || lw > 256 || lh > 256 {
            continue;
        }
        let lw = lw as u32;
        let lh = lh as u32;
        let start = face.lightofs as usize;
        let byte_len = (lw as usize) * (lh as usize) * 4;
        if start + byte_len > lighting.len() {
            continue;
        }
        total_area += (lw as u64 + 2) * (lh as u64 + 2);
        items.push((idx, lw, lh, start));
    }

    // Sort tallest first for tight shelf packing.
    items.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.1.cmp(&a.1)));

    // Choose a power-of-two atlas size that comfortably fits all padded patches.
    let mut atlas_dim: u32 = 256;
    while (atlas_dim as u64) * (atlas_dim as u64) < total_area * 14 / 10 && atlas_dim < 4096 {
        atlas_dim *= 2;
    }

    let mut rgba = vec![0u8; (atlas_dim as usize) * (atlas_dim as usize) * 4];

    // Reserve (0..4, 0..4) as neutral 1.0 lightmap (encoded ~186 so pow(186/255, 2.2) * 2.0 ≈ 1.0).
    for y in 0..4u32 {
        for x in 0..4u32 {
            let dst = ((y * atlas_dim + x) * 4) as usize;
            rgba[dst..dst + 4].copy_from_slice(&[186, 186, 186, 255]);
        }
    }

    let mut cursor_x: u32 = 4;
    let mut cursor_y: u32 = 0;
    let mut shelf_h: u32 = 4;
    let mut lit_faces: usize = 0;

    for (face_idx, lw, lh, byte_start) in items {
        let pw = lw + 2;
        let ph = lh + 2;
        if cursor_x + pw > atlas_dim {
            cursor_x = 0;
            cursor_y += shelf_h;
            shelf_h = 0;
        }
        if cursor_y + ph > atlas_dim {
            // Atlas full; remaining faces safely fall back to neutral patch.
            continue;
        }

        let inner_x = cursor_x + 1;
        let inner_y = cursor_y + 1;
        rects[face_idx] = Some([inner_x, inner_y, lw, lh]);
        lit_faces += 1;

        // Decode luxels into inner rect (inner_x..inner_x+lw, inner_y..inner_y+lh).
        for y in 0..lh {
            for x in 0..lw {
                let src = byte_start + ((y * lw + x) as usize) * 4;
                let px = decode_rgbexp32(
                    lighting[src],
                    lighting[src + 1],
                    lighting[src + 2],
                    lighting[src + 3] as i8,
                );
                let dst = (((inner_y + y) * atlas_dim + (inner_x + x)) * 4) as usize;
                rgba[dst..dst + 4].copy_from_slice(&px);
            }
        }

        // Duplicate 1px border (clamp-to-edge) around the patch to prevent atlas bleed.
        for x in 0..lw {
            let top_src = ((inner_y * atlas_dim + inner_x + x) * 4) as usize;
            let top_dst = (((inner_y - 1) * atlas_dim + inner_x + x) * 4) as usize;
            let px = [rgba[top_src], rgba[top_src + 1], rgba[top_src + 2], 255];
            rgba[top_dst..top_dst + 4].copy_from_slice(&px);

            let bot_src = (((inner_y + lh - 1) * atlas_dim + inner_x + x) * 4) as usize;
            let bot_dst = (((inner_y + lh) * atlas_dim + inner_x + x) * 4) as usize;
            let px = [rgba[bot_src], rgba[bot_src + 1], rgba[bot_src + 2], 255];
            rgba[bot_dst..bot_dst + 4].copy_from_slice(&px);
        }
        for y in 0..ph {
            let row = cursor_y + y;
            let l_src = ((row * atlas_dim + inner_x) * 4) as usize;
            let l_dst = ((row * atlas_dim + cursor_x) * 4) as usize;
            let px = [rgba[l_src], rgba[l_src + 1], rgba[l_src + 2], 255];
            rgba[l_dst..l_dst + 4].copy_from_slice(&px);

            let r_src = ((row * atlas_dim + inner_x + lw - 1) * 4) as usize;
            let r_dst = ((row * atlas_dim + inner_x + lw) * 4) as usize;
            let px = [rgba[r_src], rgba[r_src + 1], rgba[r_src + 2], 255];
            rgba[r_dst..r_dst + 4].copy_from_slice(&px);
        }

        cursor_x += pw;
        shelf_h = shelf_h.max(ph);
    }

    (
        LightmapAtlas {
            width: atlas_dim,
            height: atlas_dim,
            rgba,
            lit_faces,
        },
        rects,
    )
}

/// Decodes a Source Engine `ColorRGBExp32` luxel into sRGB-encoded RGBA8 with 2× overbright range.
fn decode_rgbexp32(r: u8, g: u8, b: u8, exponent: i8) -> [u8; 4] {
    let scale = 2.0f32.powi(exponent as i32) / 255.0;
    let enc = |ch: u8| -> u8 {
        let linear = (ch as f32 * scale).max(0.0);
        // Divide by 2.0 so values up to 2.0 fit in [0, 1] (multiplied back by 2.0 in shader),
        // with gentle highlight rolloff above 2.0.
        let half = linear * 0.5;
        let rolled = half / (1.0 + half * 0.15);
        (rolled.powf(1.0 / 2.2).clamp(0.0, 1.0) * 255.0).round() as u8
    };
    [enc(r), enc(g), enc(b), 255]
}

/// Builds the Source Engine `AngleMatrix` rotation for `(pitch, yaw, roll)` in degrees
/// operating in Source Z-up coordinates (`+X forward, +Y left, +Z up`).
pub fn source_angles_matrix(angles_deg: Vec3) -> glam::Mat3 {
    let (sp, cp) = angles_deg.x.to_radians().sin_cos();
    let (sy, cy) = angles_deg.y.to_radians().sin_cos();
    let (sr, cr) = angles_deg.z.to_radians().sin_cos();

    let col_x = Vec3::new(cp * cy, cp * sy, -sp);
    let col_y = Vec3::new(sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, sr * cp);
    let col_z = Vec3::new(cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp);
    glam::Mat3::from_cols(col_x, col_y, col_z)
}

/// The `(pitch, yaw, roll)` angles of a rotation: the inverse of `source_angles_matrix`.
pub fn source_matrix_angles(m: glam::Mat3) -> Vec3 {
    let (forward, left, up) = (m.x_axis, m.y_axis, m.z_axis);
    let flat = forward.x.hypot(forward.y);
    let pitch = (-forward.z).atan2(flat);
    let (yaw, roll) = if flat > 1e-4 {
        (forward.y.atan2(forward.x), left.z.atan2(up.z))
    } else {
        ((-left.x).atan2(left.y), 0.0) // straight up or down: all turn goes into yaw
    };
    Vec3::new(pitch, yaw, roll).map(f32::to_degrees)
}

/// Parses `LUMP_GAME_LUMP` (35) and extracts all `sprp` static prop placements (v4, 56 bytes/prop).
fn parse_static_props(data: &[u8], lump: LumpDir) -> Vec<BspStaticProp> {
    if lump.length < 4 || lump.offset.saturating_add(lump.length) > data.len() {
        return Vec::new();
    }
    let header = &data[lump.offset..lump.offset + lump.length];
    let count = read_i32(header, 0).max(0) as usize;
    if count == 0 || 4 + count * 16 > header.len() {
        return Vec::new();
    }

    for i in 0..count {
        let base = 4 + i * 16;
        let id = &header[base..base + 4];
        if id != b"prps" && id != b"sprp" {
            continue;
        }
        let file_ofs = read_i32(header, base + 8).max(0) as usize;
        let file_len = read_i32(header, base + 12).max(0) as usize;
        if file_len < 12 || file_ofs.saturating_add(file_len) > data.len() {
            continue;
        }
        let sprp = &data[file_ofs..file_ofs + file_len];
        let mut cursor = 0usize;

        // 1. Model dictionary: i32 count + count * [u8; 128]
        if cursor + 4 > sprp.len() {
            return Vec::new();
        }
        let dict_count = read_i32(sprp, cursor).max(0) as usize;
        cursor += 4;
        if cursor + dict_count * 128 > sprp.len() {
            return Vec::new();
        }
        let mut dict = Vec::with_capacity(dict_count);
        for d in 0..dict_count {
            let entry = &sprp[cursor + d * 128..cursor + (d + 1) * 128];
            let end = entry.iter().position(|&b| b == 0).unwrap_or(entry.len());
            dict.push(
                String::from_utf8_lossy(&entry[..end])
                    .replace('\\', "/")
                    .to_owned(),
            );
        }
        cursor += dict_count * 128;

        // 2. Leaf list: i32 count + count * u16
        if cursor + 4 > sprp.len() {
            return Vec::new();
        }
        let leaf_count = read_i32(sprp, cursor).max(0) as usize;
        cursor += 4 + leaf_count * 2;

        // 3. Prop array: i32 count + count * StaticPropLump_t (56 bytes for VTMB v4)
        if cursor + 4 > sprp.len() {
            return Vec::new();
        }
        let prop_count = read_i32(sprp, cursor).max(0) as usize;
        cursor += 4;
        if prop_count == 0 {
            return Vec::new();
        }
        let remaining = sprp.len().saturating_sub(cursor);
        let stride = remaining / prop_count;
        if stride < 56 {
            return Vec::new();
        }

        let mut props = Vec::with_capacity(prop_count);
        for p in 0..prop_count {
            let off = cursor + p * stride;
            if off + 56 > sprp.len() {
                break;
            }
            let c = &sprp[off..off + stride];
            let origin_src = Vec3::new(read_f32(c, 0), read_f32(c, 4), read_f32(c, 8));
            let angles_deg = Vec3::new(read_f32(c, 12), read_f32(c, 16), read_f32(c, 20));
            let prop_type = read_u16(c, 24) as usize;
            let solid = c[30];
            let flags = c[31];
            let skin = read_i32(c, 32);
            let lighting_origin_src = Vec3::new(read_f32(c, 44), read_f32(c, 48), read_f32(c, 52));
            let Some(model_name) = dict.get(prop_type).cloned() else {
                continue;
            };
            props.push(BspStaticProp {
                origin_src,
                angles_deg,
                model_name,
                skin,
                solid,
                flags,
                lighting_origin_src,
            });
        }
        return props;
    }

    Vec::new()
}

pub(crate) fn is_tool_material(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("tools/")
        || lower.contains("toolsnodraw")
        || lower.contains("toolsskybox")
        || lower.contains("toolsclip")
        || lower.contains("toolstrigger")
        || lower.contains("toolsinvisible")
        || lower.contains("toolsareaportal")
        || lower.contains("toolsoccluder")
        || lower.contains("toolshint")
        || lower.contains("toolsskip")
}

pub(crate) fn face_color(texdata: Option<&BspTexData>) -> [f32; 3] {
    let Some(td) = texdata else {
        return [0.42, 0.40, 0.44];
    };
    let [r, g, b] = td.reflectivity;
    if r + g + b > 0.02 {
        [
            (r.sqrt() * 0.85 + 0.08).clamp(0.08, 0.92),
            (g.sqrt() * 0.85 + 0.08).clamp(0.08, 0.92),
            (b.sqrt() * 0.85 + 0.08).clamp(0.08, 0.92),
        ]
    } else {
        let mut h: u32 = 2166136261;
        for byte in td.material_name.bytes() {
            h ^= byte as u32;
            h = h.wrapping_mul(16777619);
        }
        [
            0.24 + ((h & 0xFF) as f32 / 255.0) * 0.30,
            0.22 + (((h >> 8) & 0xFF) as f32 / 255.0) * 0.28,
            0.25 + (((h >> 16) & 0xFF) as f32 / 255.0) * 0.30,
        ]
    }
}

/// Parses Source's plain-text Entity Lump (`{ "key" "value" ... }`).
pub fn parse_entity_lump(text: &str) -> Vec<BspEntity> {
    let mut entities = Vec::new();
    let mut current: Option<BspEntity> = None;
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if b == 0 {
            break;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'{' {
            current = Some(BspEntity::default());
            i += 1;
            continue;
        }
        if b == b'}' {
            if let Some(ent) = current.take() {
                entities.push(ent);
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            let key = read_quoted(text, &mut i);
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'"' {
                let val = read_quoted(text, &mut i);
                if let Some(ent) = current.as_mut() {
                    ent.properties.push((key, val));
                }
            }
            continue;
        }
        i += 1;
    }
    entities
}

fn read_quoted(text: &str, i: &mut usize) -> String {
    let bytes = text.as_bytes();
    if *i < bytes.len() && bytes[*i] == b'"' {
        *i += 1;
    }
    let start = *i;
    // `\"` does not end a value (`masterRefill(\"box1 2\")` in several maps); kept as written.
    while *i < bytes.len() && bytes[*i] != b'"' {
        if bytes[*i] == b'\\' && bytes.get(*i + 1) == Some(&b'"') {
            *i += 1;
        }
        *i += 1;
    }
    let out = text[start..(*i).min(bytes.len())].to_owned();
    if *i < bytes.len() && bytes[*i] == b'"' {
        *i += 1;
    }
    out
}

fn parse_vec3(s: &str) -> Option<Vec3> {
    let mut parts = s.split_whitespace();
    let x = parts.next()?.parse::<f32>().ok()?;
    let y = parts.next()?.parse::<f32>().ok()?;
    let z = parts.next()?.parse::<f32>().ok()?;
    Some(Vec3::new(x, y, z))
}

fn read_cstr(data: &[u8], offset: usize) -> Option<String> {
    if offset >= data.len() {
        return None;
    }
    let slice = &data[offset..];
    let len = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    Some(String::from_utf8_lossy(&slice[..len]).into_owned())
}

fn read_vec3(data: &[u8], off: usize) -> Vec3 {
    Vec3::new(read_f32(data, off), read_f32(data, off + 4), read_f32(data, off + 8))
}

fn read_i32(data: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

fn read_i16(data: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([data[off], data[off + 1]])
}

fn read_u16(data: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([data[off], data[off + 1]])
}

fn read_f32(data: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_synthetic_vtmb_bsp_v17_with_lightmap() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"VBSP");
        buf.extend_from_slice(&17i32.to_le_bytes());
        let lump_table_offset = buf.len();
        buf.resize(lump_table_offset + HEADER_LUMPS * 16 + 4, 0);

        let write_lump = |buf: &mut Vec<u8>, idx: usize, payload: &[u8]| {
            let offset = buf.len() as i32;
            let len = payload.len() as i32;
            buf.extend_from_slice(payload);
            let dir = lump_table_offset + idx * 16;
            buf[dir..dir + 4].copy_from_slice(&offset.to_le_bytes());
            buf[dir + 4..dir + 8].copy_from_slice(&len.to_le_bytes());
        };

        let ent = b"{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"info_player_start\"\n\"origin\" \"64 128 32\"\n}\n\0";
        write_lump(&mut buf, LUMP_ENTITIES, ent);

        let mut plane = [0u8; DPLANE_SIZE];
        plane[8..12].copy_from_slice(&1.0f32.to_le_bytes());
        write_lump(&mut buf, LUMP_PLANES, &plane);

        write_lump(&mut buf, LUMP_TEXDATA_STRING_DATA, b"concrete/sm_floor\0");
        write_lump(&mut buf, LUMP_TEXDATA_STRING_TABLE, &0i32.to_le_bytes());

        let mut td = [0u8; DTEXDATA_SIZE];
        td[0..4].copy_from_slice(&0.5f32.to_le_bytes());
        td[4..8].copy_from_slice(&0.2f32.to_le_bytes());
        td[8..12].copy_from_slice(&0.2f32.to_le_bytes());
        td[16..20].copy_from_slice(&256i32.to_le_bytes());
        td[20..24].copy_from_slice(&256i32.to_le_bytes());
        write_lump(&mut buf, LUMP_TEXDATA, &td);

        let mut verts = Vec::new();
        for [x, y, z] in [
            [0.0f32, 0.0, 0.0],
            [0.0, 128.0, 0.0], // clockwise from above, like the game's maps
            [128.0, 128.0, 0.0],
            [128.0, 0.0, 0.0],
        ] {
            verts.extend_from_slice(&x.to_le_bytes());
            verts.extend_from_slice(&y.to_le_bytes());
            verts.extend_from_slice(&z.to_le_bytes());
        }
        write_lump(&mut buf, LUMP_VERTEXES, &verts);

        let mut ti = [0u8; DTEXINFO_SIZE];
        ti[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        ti[20..24].copy_from_slice(&1.0f32.to_le_bytes());
        ti[32..36].copy_from_slice(&(1.0f32 / 16.0).to_le_bytes());
        ti[52..56].copy_from_slice(&(1.0f32 / 16.0).to_le_bytes());
        write_lump(&mut buf, LUMP_TEXINFO, &ti);

        let mut edges = Vec::new();
        for [a, b] in [[0u16, 1], [1, 2], [2, 3], [3, 0]] {
            edges.extend_from_slice(&a.to_le_bytes());
            edges.extend_from_slice(&b.to_le_bytes());
        }
        write_lump(&mut buf, LUMP_EDGES, &edges);

        let mut surfedges = Vec::new();
        for se in [0i32, 1, 2, 3] {
            surfedges.extend_from_slice(&se.to_le_bytes());
        }
        write_lump(&mut buf, LUMP_SURFEDGES, &surfedges);

        // Lump 8: 2x2 luxel lightmap (4 * 4 = 16 bytes, bright warm amber)
        let mut light = Vec::new();
        for _ in 0..4 {
            light.extend_from_slice(&[220u8, 160, 90, 1]);
        }
        write_lump(&mut buf, LUMP_LIGHTING, &light);

        // Lump 7: 1 VTMB v17 face (104 bytes) referencing lightofs = 0, size = (1, 1) -> 2x2 luxels
        let mut face = [0u8; DFACE_V17_SIZE];
        face[32..34].copy_from_slice(&0u16.to_le_bytes());
        face[36..40].copy_from_slice(&0i32.to_le_bytes());
        face[40..42].copy_from_slice(&4i16.to_le_bytes());
        face[42..44].copy_from_slice(&0i16.to_le_bytes());
        face[44..46].copy_from_slice(&(-1i16).to_le_bytes());
        face[48] = 0; // style0 = normal static light
        face[72..76].copy_from_slice(&0i32.to_le_bytes()); // lightofs = 0
        face[88..92].copy_from_slice(&1i32.to_le_bytes()); // size_x = 1 -> 2 luxels
        face[92..96].copy_from_slice(&1i32.to_le_bytes()); // size_y = 1 -> 2 luxels
        write_lump(&mut buf, LUMP_FACES, &face);

        let map = BspMap::parse(&buf).unwrap();
        assert_eq!(map.version, 17);
        assert_eq!(map.entities.len(), 2);

        let (lightmap, meshes) = map.build_meshes();
        let mesh = &meshes[0];
        assert_eq!(mesh.vertices.len(), 6);
        assert_eq!(mesh.batches.len(), 1);
        assert_eq!(mesh.batches[0].material_name, "concrete/sm_floor");
        assert_eq!(lightmap.lit_faces, 1);
        // a decal over the edge of the floor is cut to it
        let decal = map.build_decal(Vec3::new(0.0, 64.0, 2.0), Vec2::splat(16.0)).unwrap();
        let min_x = decal.iter().map(|v| v.pos.x).fold(f32::INFINITY, f32::min);
        assert!(min_x.abs() < 0.01, "{min_x}");
        assert!(map.build_decal(Vec3::new(0.0, 64.0, 40.0), Vec2::ONE).is_none());
    }

    #[test]
    fn angles_survive_the_matrix() {
        for a in [[0.0, 0.0, 0.0], [10.0, 200.0 - 360.0, 30.0], [-80.0, 45.0, -170.0], [90.0, 30.0, 0.0]] {
            let m = source_angles_matrix(Vec3::from(a));
            let back = source_angles_matrix(source_matrix_angles(m));
            assert!((m.x_axis - back.x_axis).length() < 1e-3 && (m.y_axis - back.y_axis).length() < 1e-3, "{a:?}");
        }
    }
}
