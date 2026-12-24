//! Troika VTMB Studio Model (`.mdl` v2531 + `.dx80.vtx`/`.dx7_2bone.vtx` v107) parser.
//!
//! VTMB's 2004 Source branch stores vertices directly inside `.mdl` (no `.vvd` file) using
//! three vertex encodings (`vtype` 0 = uncompressed 44B skinned, 1 = 12B u16 quantized,
//! 2 = 8B u8 quantized) paired with VTX v107 triangle strip groups.

use glam::{Affine3A, Vec2, Vec3};
use thiserror::Error;

use crate::anim::{Bone, read_bones};

const STRIP_GROUP_STATIC_PROP_VERTICES: u8 = 0x10;
const STRIP_IS_QUADLIST_REG: u8 = 0x02;
const STRIP_IS_QUADLIST_EXTRA: u8 = 0x04;

#[derive(Debug, Error)]
pub enum MdlError {
    #[error("MDL file too small ({0} bytes)")]
    TooSmall(usize),
    #[error("invalid MDL magic (expected `IDST`)")]
    InvalidMagic,
    #[error("unsupported MDL version {0} (expected 2531 for VTMB)")]
    UnsupportedVersion(u32),
    #[error("VTX file too small ({0} bytes)")]
    VtxTooSmall(usize),
    #[error("unsupported VTX version {0} (expected 107 for VTMB)")]
    UnsupportedVtxVersion(u32),
    #[error("malformed MDL/VTX offset out of bounds")]
    OutOfBounds,
}

/// Quick header metadata for Asset Inspector previews without needing the paired `.vtx`.
#[derive(Debug, Clone)]
pub struct MdlInfo {
    pub name: String,
    pub version: u32,
    pub flags: u32,
    pub hull_min: Vec3,
    pub hull_max: Vec3,
    pub bone_count: u32,
    pub body_part_count: u32,
    pub materials: Vec<String>,
    pub material_paths: Vec<String>,
    pub skin_family_count: usize,
}

/// Decoded model vertex in Source Z-up local space.
#[derive(Debug, Clone, Copy)]
pub struct MdlVertex {
    pub pos_src: Vec3,
    pub normal_src: Vec3,
    pub uv: Vec2,
    /// Up to four bones that move it, each with its share out of 255.
    pub bones: [(u8, u8); 4],
}

/// Moved by the first bone alone.
const ONE_BONE: [(u8, u8); 4] = [(0, 255), (0, 0), (0, 0), (0, 0)];

/// Triangulated submesh sharing a single MDL material slot.
#[derive(Debug, Clone)]
pub struct MdlSubMesh {
    pub material_index: usize,
    pub vertices: Vec<MdlVertex>,
}

/// Parsed VTMB `.mdl` (v2531) + `.vtx` (v107) LOD 0 renderable model.
#[derive(Debug, Clone)]
pub struct MdlModel {
    pub info: MdlInfo,
    pub skin_families: Vec<Vec<usize>>,
    pub submeshes: Vec<MdlSubMesh>,
    pub bones: Vec<Bone>,
    pub bounds_min_src: Vec3,
    pub bounds_max_src: Vec3,
}

impl MdlModel {
    /// Inspects `.mdl` header metadata (materials, search paths, skins, hull) without requiring `.vtx`.
    pub fn inspect(mdl: &[u8]) -> Result<MdlInfo, MdlError> {
        let hdr = parse_mdl_header(mdl)?;
        let materials = parse_mdl_materials(mdl, &hdr)?;
        let material_paths = parse_mdl_material_paths(mdl, &hdr)?;
        Ok(MdlInfo {
            name: hdr.name,
            version: hdr.version,
            flags: hdr.flags,
            hull_min: hdr.hull_min,
            hull_max: hdr.hull_max,
            bone_count: hdr.bone_count,
            body_part_count: hdr.body_part_count,
            materials,
            material_paths,
            skin_family_count: hdr.skin_family_count as usize,
        })
    }

    /// Parses a VTMB `.mdl` (v2531) together with its paired `.dx80.vtx` / `.dx7_2bone.vtx` (v107)
    /// and builds triangulated LOD 0 submeshes in Source Z-up local coordinates.
    pub fn parse(mdl: &[u8], vtx: &[u8]) -> Result<Self, MdlError> {
        let hdr = parse_mdl_header(mdl)?;
        let materials = parse_mdl_materials(mdl, &hdr)?;
        let material_paths = parse_mdl_material_paths(mdl, &hdr)?;
        let skin_families = parse_skin_families(mdl, &hdr);
        let mdl_body_parts = parse_mdl_body_parts(mdl, &hdr)?;
        let vtx_body_parts = parse_vtx_v107(vtx)?;

        let mut left = vtx.len(); // as many corners as there can be
        let mut submeshes: Vec<MdlSubMesh> = Vec::new();
        let mut bounds_min_src = Vec3::splat(f32::INFINITY);
        let mut bounds_max_src = Vec3::splat(f32::NEG_INFINITY);

        for (mdl_bp, vtx_bp) in mdl_body_parts.iter().zip(vtx_body_parts.iter()) {
            // Default active bodygroup is submodel 0 (matching Source Engine `body = 0`).
            let (Some(mdl_model), Some(vtx_model)) = (mdl_bp.models.first(), vtx_bp.models.first())
            else {
                continue;
            };
            if mdl_model.vertices.is_empty() {
                continue;
            }
            let Some(vtx_lod0) = vtx_model.lods.first() else {
                continue;
            };

            for (mdl_mesh, vtx_mesh) in mdl_model.meshes.iter().zip(vtx_lod0.meshes.iter()) {
                let mut tri_verts: Vec<MdlVertex> = Vec::new();
                let vert_base = mdl_mesh.vertex_index_start as usize;

                for sg in &vtx_mesh.strip_groups {
                    for strip in &sg.strips {
                        let start = strip.index_mesh_offset as usize;
                        let count = strip.index_count as usize;
                        if start + count > sg.indices.len() {
                            continue;
                        }
                        let strip_indices = &sg.indices[start..start + count];
                        left = left.checked_sub(count).ok_or(MdlError::OutOfBounds)?;

                        let lookup = |sg_idx: u16| -> Option<MdlVertex> {
                            let orig = *sg.orig_mesh_verts.get(sg_idx as usize)? as usize;
                            let v = *mdl_model.vertices.get(vert_base + orig)?;
                            Some(v)
                        };

                        if (strip.flags & (STRIP_IS_QUADLIST_REG | STRIP_IS_QUADLIST_EXTRA)) != 0 {
                            for quad in strip_indices.chunks_exact(4) {
                                if let (Some(a), Some(b), Some(c), Some(d)) = (
                                    lookup(quad[0]),
                                    lookup(quad[1]),
                                    lookup(quad[2]),
                                    lookup(quad[3]),
                                ) {
                                    for v in [a, b, c, a, c, d] {
                                        bounds_min_src = bounds_min_src.min(v.pos_src);
                                        bounds_max_src = bounds_max_src.max(v.pos_src);
                                        tri_verts.push(v);
                                    }
                                }
                            }
                        } else {
                            // Standard IS_TRILIST (0x01) — all VTMB VTX v107 models use triangle lists.
                            for tri in strip_indices.chunks_exact(3) {
                                if let (Some(a), Some(b), Some(c)) =
                                    (lookup(tri[0]), lookup(tri[1]), lookup(tri[2]))
                                {
                                    for v in [a, b, c] {
                                        bounds_min_src = bounds_min_src.min(v.pos_src);
                                        bounds_max_src = bounds_max_src.max(v.pos_src);
                                        tri_verts.push(v);
                                    }
                                }
                            }
                        }
                    }
                }

                if !tri_verts.is_empty() {
                    submeshes.push(MdlSubMesh {
                        material_index: mdl_mesh.material_index as usize,
                        vertices: tri_verts,
                    });
                }
            }
        }

        if !bounds_min_src.is_finite() {
            bounds_min_src = hdr.hull_min;
            bounds_max_src = hdr.hull_max;
        }

        Ok(Self {
            info: MdlInfo {
                name: hdr.name,
                version: hdr.version,
                flags: hdr.flags,
                hull_min: hdr.hull_min,
                hull_max: hdr.hull_max,
                bone_count: hdr.bone_count,
                body_part_count: hdr.body_part_count,
                materials,
                material_paths,
                skin_family_count: hdr.skin_family_count as usize,
            },
            skin_families,
            submeshes,
            bones: read_bones(mdl),
            bounds_min_src,
            bounds_max_src,
        })
    }

    /// A vertex's place and direction when its bones are moved by `pose`.
    pub fn posed(v: &MdlVertex, pose: &[Affine3A]) -> (Vec3, Vec3) {
        let (mut at, mut normal) = (Vec3::ZERO, Vec3::ZERO);
        for (bone, share) in v.bones {
            if let Some(m) = pose.get(usize::from(bone)).filter(|_| share > 0) {
                let share = f32::from(share) / 255.0;
                at += m.transform_point3(v.pos_src) * share;
                normal += m.transform_vector3(v.normal_src) * share;
            }
        }
        (at, normal.normalize_or_zero())
    }

    /// Resolves the material name for `material_index` under the requested `skin` family.
    pub fn material_for_skin(&self, material_index: usize, skin: i32) -> Option<&str> {
        let skin_idx = usize::try_from(skin).ok().unwrap_or(0);
        let mapped = self
            .skin_families
            .get(skin_idx)
            .and_then(|row| row.get(material_index).copied())
            .unwrap_or(material_index);
        self.info.materials.get(mapped).map(String::as_str)
    }

    /// Returns candidate VMT paths (without `materials/` prefix or `.vmt` suffix) for a material name.
    pub fn material_candidates(&self, material_name: &str) -> Vec<String> {
        let clean = material_name
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_owned();
        let mut out = Vec::with_capacity(self.info.material_paths.len() + 1);
        for dir in &self.info.material_paths {
            let d = dir.replace('\\', "/");
            let d = d.trim_matches('/');
            if d.is_empty() {
                continue;
            }
            out.push(format!("{d}/{clean}"));
        }
        out.push(clean);
        out
    }

    pub fn triangle_count(&self) -> usize {
        self.submeshes.iter().map(|s| s.vertices.len() / 3).sum()
    }
}

struct MdlHeaderV2531 {
    version: u32,
    name: String,
    hull_min: Vec3,
    hull_max: Vec3,
    flags: u32,
    bone_count: u32,
    texture_count: u32,
    texture_offset: u32,
    texture_path_count: u32,
    texture_path_offset: u32,
    skin_reference_count: u32,
    skin_family_count: u32,
    skin_family_offset: u32,
    body_part_count: u32,
    body_part_offset: u32,
}

fn parse_mdl_header(data: &[u8]) -> Result<MdlHeaderV2531, MdlError> {
    if data.len() < 328 {
        return Err(MdlError::TooSmall(data.len()));
    }
    if &data[0..4] != b"IDST" {
        return Err(MdlError::InvalidMagic);
    }
    let version = read_u32(data, 4);
    if version != 2531 {
        return Err(MdlError::UnsupportedVersion(version));
    }

    let name = read_fixed_cstr(&data[12..140]);
    let hull_min = Vec3::new(read_f32(data, 180), read_f32(data, 184), read_f32(data, 188));
    let hull_max = Vec3::new(read_f32(data, 192), read_f32(data, 196), read_f32(data, 200));
    let flags = read_u32(data, 228);
    let bone_count = read_u32(data, 240);
    let texture_count = read_u32(data, 292);
    let texture_offset = read_u32(data, 296);
    let texture_path_count = read_u32(data, 300);
    let texture_path_offset = read_u32(data, 304);
    let skin_reference_count = read_u32(data, 308);
    let skin_family_count = read_u32(data, 312);
    let skin_family_offset = read_u32(data, 316);
    let body_part_count = read_u32(data, 320);
    let body_part_offset = read_u32(data, 324);

    Ok(MdlHeaderV2531 {
        version,
        name,
        hull_min,
        hull_max,
        flags,
        bone_count,
        texture_count,
        texture_offset,
        texture_path_count,
        texture_path_offset,
        skin_reference_count,
        skin_family_count,
        skin_family_offset,
        body_part_count,
        body_part_offset,
    })
}

fn parse_mdl_materials(data: &[u8], hdr: &MdlHeaderV2531) -> Result<Vec<String>, MdlError> {
    let count = hdr.texture_count as usize;
    let base = hdr.texture_offset as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    if base.saturating_add(count * 20) > data.len() {
        return Err(MdlError::OutOfBounds);
    }
    let mut out = Vec::new();
    for i in 0..count {
        let entry = base + i * 20;
        let name_rel = read_i32(data, entry);
        let name_off = (entry as isize + name_rel as isize).max(0) as usize;
        out.push(read_cstr(data, name_off).unwrap_or_default());
    }
    Ok(out)
}

fn parse_mdl_material_paths(data: &[u8], hdr: &MdlHeaderV2531) -> Result<Vec<String>, MdlError> {
    let count = hdr.texture_path_count as usize;
    let base = hdr.texture_path_offset as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    if base.saturating_add(count * 4) > data.len() {
        return Err(MdlError::OutOfBounds);
    }
    let mut out = Vec::new();
    for i in 0..count {
        let str_off = read_i32(data, base + i * 4).max(0) as usize;
        out.push(read_cstr(data, str_off).unwrap_or_default());
    }
    Ok(out)
}

fn parse_skin_families(data: &[u8], hdr: &MdlHeaderV2531) -> Vec<Vec<usize>> {
    let fam_count = hdr.skin_family_count as usize;
    let ref_count = hdr.skin_reference_count as usize;
    let base = hdr.skin_family_offset as usize;
    if fam_count == 0 || ref_count == 0 || fam_count.saturating_mul(ref_count).saturating_mul(2).saturating_add(base) > data.len()
    {
        return Vec::new();
    }
    let mut families = Vec::new();
    for f in 0..fam_count {
        let mut row = Vec::new();
        for r in 0..ref_count {
            let off = base + (f * ref_count + r) * 2;
            row.push(read_u16(data, off) as usize);
        }
        families.push(row);
    }
    families
}

struct MdlBodyPart {
    models: Vec<MdlSubModel>,
}

struct MdlSubModel {
    meshes: Vec<MdlMeshHeader>,
    vertices: Vec<MdlVertex>,
}

struct MdlMeshHeader {
    material_index: u32,
    vertex_index_start: u32,
}

fn parse_mdl_body_parts(data: &[u8], hdr: &MdlHeaderV2531) -> Result<Vec<MdlBodyPart>, MdlError> {
    let count = hdr.body_part_count as usize;
    let base = hdr.body_part_offset as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    if base.saturating_add(count * 16) > data.len() {
        return Err(MdlError::OutOfBounds);
    }
    let mut body_parts = Vec::new();
    for i in 0..count {
        let bp_off = base + i * 16;
        let model_count = read_u32(data, bp_off + 4) as usize;
        let models_base = whither(data, bp_off, 12);
        let mut models = Vec::new();
        // Each ModelV2531 struct is 224 bytes:
        // 128 name + 4 type + 4 radius + 20 (mesh/vert/tan) + 4 vtype + 24 (voff/vscl) + 16 (att/eye) + 24 skip = 224
        const MODEL_V2531_SIZE: usize = 224;
        if model_count > 0 && models_base.saturating_add(model_count * MODEL_V2531_SIZE) <= data.len()
        {
            for m in 0..model_count {
                let m_off = models_base + m * MODEL_V2531_SIZE;
                let mesh_count = read_u32(data, m_off + 136) as usize;
                let mesh_rel = read_u32(data, m_off + 140) as usize;
                let vertex_count = read_u32(data, m_off + 144) as usize;
                let vertex_rel = read_u32(data, m_off + 148) as usize;
                let vtype = read_u32(data, m_off + 156);
                let voffset = Vec3::new(
                    read_f32(data, m_off + 160),
                    read_f32(data, m_off + 164),
                    read_f32(data, m_off + 168),
                );
                let vscale = Vec3::new(
                    read_f32(data, m_off + 172),
                    read_f32(data, m_off + 176),
                    read_f32(data, m_off + 180),
                );

                // Parse MeshV2531 headers (60 bytes each)
                let mut meshes = Vec::new();
                let meshes_base = m_off + mesh_rel;
                if mesh_count > 0 && meshes_base.saturating_add(mesh_count * 60) <= data.len() {
                    for k in 0..mesh_count {
                        let k_off = meshes_base + k * 60;
                        meshes.push(MdlMeshHeader {
                            material_index: read_u32(data, k_off),
                            vertex_index_start: read_u32(data, k_off + 12),
                        });
                    }
                }

                // Decode vertices (vtype 0, 1, or 2)
                let verts_base = m_off + vertex_rel;
                let vertices = decode_v2531_vertices(data, verts_base, vertex_count, vtype, voffset, vscale);
                models.push(MdlSubModel { meshes, vertices });
            }
        }
        body_parts.push(MdlBodyPart { models });
    }
    Ok(body_parts)
}

/// Three shares, a count (its rest by 5), then four bone numbers. The fourth share is what is left.
fn skinned_bones(v: &[u8]) -> [(u8, u8); 4] {
    let count = usize::from(v[3] % 5).max(1);
    let mut left = 255u8;
    std::array::from_fn(|i| {
        if i >= count {
            return (0, 0);
        }
        let share = if i + 1 == count { left } else { v[i].min(left) };
        left -= share;
        (u8::try_from(read_u16(v, 4 + i * 2)).unwrap_or(0), share)
    })
}

fn decode_v2531_vertices(
    data: &[u8],
    base: usize,
    count: usize,
    vtype: u32,
    voffset: Vec3,
    vscale: Vec3,
) -> Vec<MdlVertex> {
    if count == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    match vtype {
        0 => {
            // 44 bytes: weight[3] + pad + bone_id[3] + pad (12B), pos[3f] (12B), normal[3f] (12B), uv[2f] (8B)
            const STRIDE: usize = 44;
            if base.saturating_add(count * STRIDE) > data.len() {
                return out;
            }
            for i in 0..count {
                let o = base + i * STRIDE;
                let pos_src = Vec3::new(read_f32(data, o + 12), read_f32(data, o + 16), read_f32(data, o + 20));
                let normal_src = Vec3::new(read_f32(data, o + 24), read_f32(data, o + 28), read_f32(data, o + 32))
                    .normalize_or_zero();
                let uv = Vec2::new(read_f32(data, o + 36), read_f32(data, o + 40));
                out.push(MdlVertex {
                    pos_src,
                    normal_src,
                    uv,
                    bones: skinned_bones(&data[o..o + 12]),
                });
            }
        }
        1 => {
            // 12 bytes: pos[3 x u16], normal[3 x u8], u: u8, pad: u8, v: u8
            const STRIDE: usize = 12;
            if base.saturating_add(count * STRIDE) > data.len() {
                return out;
            }
            for i in 0..count {
                let o = base + i * STRIDE;
                let px = read_u16(data, o) as f32;
                let py = read_u16(data, o + 2) as f32;
                let pz = read_u16(data, o + 4) as f32;
                let pos_src = Vec3::new(px, py, pz) * vscale + voffset;
                let normal_src = Vec3::new(
                    data[o + 6] as f32 / 127.5 - 1.0,
                    data[o + 7] as f32 / 127.5 - 1.0,
                    data[o + 8] as f32 / 127.5 - 1.0,
                )
                .normalize_or_zero();
                let uv = Vec2::new(data[o + 9] as f32 / 255.0, data[o + 11] as f32 / 255.0);
                out.push(MdlVertex {
                    pos_src,
                    normal_src,
                    uv,
                    bones: ONE_BONE,
                });
            }
        }
        2 => {
            // 8 bytes: pos[3 x u8], normal_xy[2 x i8], u: u8, normal_z: i8, v: u8
            const STRIDE: usize = 8;
            if base.saturating_add(count * STRIDE) > data.len() {
                return out;
            }
            for i in 0..count {
                let o = base + i * STRIDE;
                let pos_src = Vec3::new(
                    data[o] as f32 / 255.0,
                    data[o + 1] as f32 / 255.0,
                    data[o + 2] as f32 / 255.0,
                ) * vscale
                    + voffset;
                let normal_src = Vec3::new(
                    data[o + 3] as i8 as f32,
                    data[o + 4] as i8 as f32,
                    data[o + 6] as i8 as f32,
                )
                .normalize_or_zero();
                let uv = Vec2::new(data[o + 5] as f32 / 255.0, data[o + 7] as f32 / 255.0);
                out.push(MdlVertex {
                    pos_src,
                    normal_src,
                    uv,
                    bones: ONE_BONE,
                });
            }
        }
        _ => {}
    }
    out
}

// --- VTX v107 parser ---

struct VtxBodyPart {
    models: Vec<VtxModel>,
}

struct VtxModel {
    lods: Vec<VtxLod>,
}

struct VtxLod {
    meshes: Vec<VtxMesh>,
}

struct VtxMesh {
    strip_groups: Vec<VtxStripGroup>,
}

struct VtxStripGroup {
    orig_mesh_verts: Vec<u16>,
    indices: Vec<u16>,
    strips: Vec<VtxStrip>,
}

struct VtxStrip {
    index_count: u16,
    index_mesh_offset: u16,
    flags: u8,
}

fn parse_vtx_v107(data: &[u8]) -> Result<Vec<VtxBodyPart>, MdlError> {
    if data.len() < 36 {
        return Err(MdlError::VtxTooSmall(data.len()));
    }
    let version = read_u32(data, 0);
    if version != 107 {
        return Err(MdlError::UnsupportedVtxVersion(version));
    }
    let bp_count = read_u32(data, 28) as usize;
    let bp_offset = read_u32(data, 32) as usize;
    if bp_count == 0 || bp_offset.saturating_add(bp_count * 8) > data.len() {
        return Ok(Vec::new());
    }

    // Every part stands in the file once. In a damaged one the tables can lie over each other, and then
    // they would go on for ever.
    let mut left = data.len();
    let mut body_parts = Vec::new();
    for bi in 0..bp_count {
        let bo = bp_offset + bi * 8;
        let model_count = read_u32(data, bo) as usize;
        let models_at = whither(data, bo, 4);
        let mut models = Vec::new();

        if model_count > 0 && models_at.saturating_add(model_count * 8) <= data.len() {
            for mi in 0..model_count {
                let mo = models_at + mi * 8;
                let lod_count = read_i32(data, mo).max(0) as usize;
                let lo = whither(data, mo, 4);
                let mut lods = Vec::new();

                // We only need LOD 0 (first LOD), so parse just index 0 if valid.
                if lod_count > 0 && lo.saturating_add(12) <= data.len() {
                    let mesh_count = read_u32(data, lo) as usize;
                    let meshes_at = whither(data, lo, 4);
                    let mut meshes = Vec::new();

                    if mesh_count > 0 && meshes_at.saturating_add(mesh_count * 8) <= data.len()
                    {
                        for msi in 0..mesh_count {
                            let mso = meshes_at + msi * 8;
                            let sg_count = read_u16(data, mso) as usize;
                            let sg_rel = read_u32(data, mso + 4) as usize;
                            let mut strip_groups = Vec::new();

                            if sg_count > 0
                                && sg_rel > 0
                                && mso + sg_rel + sg_count * 20 <= data.len()
                            {
                                for sgi in 0..sg_count {
                                    let sgo = mso + sg_rel + sgi * 20;
                                    let vert_count = read_u16(data, sgo) as usize;
                                    let idx_count = read_u16(data, sgo + 2) as usize;
                                    let strip_count = read_u16(data, sgo + 4) as usize;
                                    left = left.checked_sub(20 + vert_count + idx_count + strip_count).ok_or(MdlError::OutOfBounds)?;
                                    let sg_flags = data[sgo + 6];
                                    let vert_rel = read_u32(data, sgo + 8) as usize;
                                    let idx_rel = read_u32(data, sgo + 12) as usize;
                                    let strip_rel = read_u32(data, sgo + 16) as usize;

                                    let mut orig_mesh_verts = Vec::new();
                                    let v_base = sgo + vert_rel;
                                    if (sg_flags & STRIP_GROUP_STATIC_PROP_VERTICES) != 0 {
                                        if v_base.saturating_add(vert_count * 2) <= data.len() {
                                            for vi in 0..vert_count {
                                                orig_mesh_verts.push(read_u16(data, v_base + vi * 2));
                                            }
                                        }
                                    } else if v_base.saturating_add(vert_count * 12) <= data.len() {
                                        for vi in 0..vert_count {
                                            orig_mesh_verts
                                                .push(read_u16(data, v_base + vi * 12 + 10));
                                        }
                                    }

                                    let mut indices = Vec::new();
                                    let i_base = sgo + idx_rel;
                                    if i_base.saturating_add(idx_count * 2) <= data.len() {
                                        for ii in 0..idx_count {
                                            indices.push(read_u16(data, i_base + ii * 2));
                                        }
                                    }

                                    let mut strips = Vec::new();
                                    let st_base = sgo + strip_rel;
                                    if st_base.saturating_add(strip_count * 16) <= data.len() {
                                        for si in 0..strip_count {
                                            let sto = st_base + si * 16;
                                            strips.push(VtxStrip {
                                                index_count: read_u16(data, sto),
                                                index_mesh_offset: read_u16(data, sto + 2),
                                                flags: data[sto + 9],
                                            });
                                        }
                                    }

                                    strip_groups.push(VtxStripGroup {
                                        orig_mesh_verts,
                                        indices,
                                        strips,
                                    });
                                }
                            }

                            meshes.push(VtxMesh { strip_groups });
                        }
                    }

                    lods.push(VtxLod { meshes });
                }

                models.push(VtxModel { lods });
            }
        }

        body_parts.push(VtxBodyPart { models });
    }

    Ok(body_parts)
}

/// Where a field points to, counted from the start of its row; that may be backwards.
fn whither(data: &[u8], row: usize, field: usize) -> usize {
    row.checked_add_signed(read_i32(data, row + field) as isize).unwrap_or(usize::MAX)
}

fn read_fixed_cstr(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).into_owned()
}

pub(crate) fn read_cstr(data: &[u8], offset: usize) -> Option<String> {
    if offset >= data.len() {
        return None;
    }
    let slice = &data[offset..];
    let len = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    Some(String::from_utf8_lossy(&slice[..len]).into_owned())
}

fn read_u16(data: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([data[off], data[off + 1]])
}

pub(crate) fn read_i32(data: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

fn read_u32(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

pub(crate) fn read_f32(data: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_vtmb_mdl_v2531_and_vtx_v107() {
        // Build a minimal valid MDL v2531 (vtype 0, 1 material, 1 bodypart, 1 model, 1 mesh, 3 verts)
        let mut mdl = vec![0u8; 328];
        mdl[0..4].copy_from_slice(b"IDST");
        mdl[4..8].copy_from_slice(&2531u32.to_le_bytes());
        mdl[12..25].copy_from_slice(b"test_prop.mdl");

        // Texture entry (20 bytes) + name string
        let tex_off = mdl.len();
        mdl.resize(tex_off + 20, 0);
        let tex_name_off = mdl.len();
        mdl.extend_from_slice(b"crate_diffuse\0");
        let name_rel = (tex_name_off - tex_off) as i32;
        mdl[tex_off..tex_off + 4].copy_from_slice(&name_rel.to_le_bytes());

        // Texture path (4 bytes offset + string)
        let tp_off = mdl.len();
        mdl.resize(tp_off + 4, 0);
        let tp_str_off = mdl.len();
        mdl.extend_from_slice(b"models/props/\0");
        mdl[tp_off..tp_off + 4].copy_from_slice(&(tp_str_off as i32).to_le_bytes());

        // Body part (16 bytes) -> ModelV2531 (224 bytes) -> MeshV2531 (60 bytes) + 3 vtype 0 verts (132 bytes)
        let bp_off = mdl.len();
        mdl.resize(bp_off + 16, 0);
        let model_off = mdl.len();
        mdl.resize(model_off + 224, 0);
        let mesh_off = mdl.len();
        mdl.resize(mesh_off + 60, 0);
        let vert_off = mdl.len();
        for pos in [[0.0f32, 0.0, 0.0], [16.0, 0.0, 0.0], [0.0, 16.0, 0.0]] {
            mdl.extend_from_slice(&[0u8; 12]); // weights + bones
            for f in pos {
                mdl.extend_from_slice(&f.to_le_bytes());
            }
            for f in [0.0f32, 0.0, 1.0] {
                mdl.extend_from_slice(&f.to_le_bytes());
            }
            for f in [0.0f32, 0.0] {
                mdl.extend_from_slice(&f.to_le_bytes());
            }
        }

        // Fill header pointers
        mdl[292..296].copy_from_slice(&1u32.to_le_bytes()); // texture_count
        mdl[296..300].copy_from_slice(&(tex_off as u32).to_le_bytes());
        mdl[300..304].copy_from_slice(&1u32.to_le_bytes()); // texture_path_count
        mdl[304..308].copy_from_slice(&(tp_off as u32).to_le_bytes());
        mdl[320..324].copy_from_slice(&1u32.to_le_bytes()); // body_part_count
        mdl[324..328].copy_from_slice(&(bp_off as u32).to_le_bytes());

        // Fill body part
        mdl[bp_off + 4..bp_off + 8].copy_from_slice(&1u32.to_le_bytes());
        mdl[bp_off + 12..bp_off + 16].copy_from_slice(&((model_off - bp_off) as u32).to_le_bytes());

        // Fill ModelV2531
        mdl[model_off + 136..model_off + 140].copy_from_slice(&1u32.to_le_bytes());
        mdl[model_off + 140..model_off + 144]
            .copy_from_slice(&((mesh_off - model_off) as u32).to_le_bytes());
        mdl[model_off + 144..model_off + 148].copy_from_slice(&3u32.to_le_bytes());
        mdl[model_off + 148..model_off + 152]
            .copy_from_slice(&((vert_off - model_off) as u32).to_le_bytes());

        // Build matching VTX v107
        let mut vtx = vec![0u8; 36];
        vtx[0..4].copy_from_slice(&107u32.to_le_bytes());
        vtx[12..16].copy_from_slice(&3u32.to_le_bytes()); // max_bones_per_vertex
        vtx[28..32].copy_from_slice(&1u32.to_le_bytes()); // bp_count
        let v_bp = vtx.len();
        vtx[32..36].copy_from_slice(&(v_bp as u32).to_le_bytes());
        vtx.resize(v_bp + 8, 0);
        let v_mod = vtx.len();
        vtx[v_bp..v_bp + 4].copy_from_slice(&1u32.to_le_bytes());
        vtx[v_bp + 4..v_bp + 8].copy_from_slice(&((v_mod - v_bp) as u32).to_le_bytes());
        vtx.resize(v_mod + 8, 0);
        let v_lod = vtx.len();
        vtx[v_mod..v_mod + 4].copy_from_slice(&1i32.to_le_bytes());
        vtx[v_mod + 4..v_mod + 8].copy_from_slice(&((v_lod - v_mod) as i32).to_le_bytes());
        vtx.resize(v_lod + 12, 0);
        let v_mesh = vtx.len();
        vtx[v_lod..v_lod + 4].copy_from_slice(&1u32.to_le_bytes());
        vtx[v_lod + 4..v_lod + 8].copy_from_slice(&((v_mesh - v_lod) as u32).to_le_bytes());
        vtx.resize(v_mesh + 8, 0);
        let v_sg = vtx.len();
        vtx[v_mesh..v_mesh + 2].copy_from_slice(&1u16.to_le_bytes());
        vtx[v_mesh + 4..v_mesh + 8].copy_from_slice(&((v_sg - v_mesh) as u32).to_le_bytes());
        vtx.resize(v_sg + 20, 0);

        // Static prop vertices (3 * u16) + indices (3 * u16) + 1 strip (16 bytes)
        let v_verts = vtx.len();
        for idx in [0u16, 1, 2] {
            vtx.extend_from_slice(&idx.to_le_bytes());
        }
        let v_idxs = vtx.len();
        for idx in [0u16, 1, 2] {
            vtx.extend_from_slice(&idx.to_le_bytes());
        }
        let v_strip = vtx.len();
        vtx.resize(v_strip + 16, 0);
        vtx[v_strip..v_strip + 2].copy_from_slice(&3u16.to_le_bytes()); // index_count
        vtx[v_strip + 9] = 0x01; // IS_TRILIST

        vtx[v_sg..v_sg + 2].copy_from_slice(&3u16.to_le_bytes());
        vtx[v_sg + 2..v_sg + 4].copy_from_slice(&3u16.to_le_bytes());
        vtx[v_sg + 4..v_sg + 6].copy_from_slice(&1u16.to_le_bytes());
        vtx[v_sg + 6] = STRIP_GROUP_STATIC_PROP_VERTICES;
        vtx[v_sg + 8..v_sg + 12].copy_from_slice(&((v_verts - v_sg) as u32).to_le_bytes());
        vtx[v_sg + 12..v_sg + 16].copy_from_slice(&((v_idxs - v_sg) as u32).to_le_bytes());
        vtx[v_sg + 16..v_sg + 20].copy_from_slice(&((v_strip - v_sg) as u32).to_le_bytes());

        let parsed = MdlModel::parse(&mdl, &vtx).unwrap();
        assert_eq!(parsed.info.name, "test_prop.mdl");
        assert_eq!(parsed.triangle_count(), 1);
        assert_eq!(parsed.material_for_skin(0, 0), Some("crate_diffuse"));
        assert_eq!(
            parsed.material_candidates("crate_diffuse")[0],
            "models/props/crate_diffuse"
        );
    }
}
