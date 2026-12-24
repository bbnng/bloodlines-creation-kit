//! Draws the scene with wgpu into a texture and hands that to the interface.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard};

use bck_project::assets::{Assets, Generation, VtfFormat};
use bck_project::{Blend, Kind, MARKER_HALF, Mesh, ProjectScene, Visibility};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};
use rune::compose::{Compositor, DeviceKey, Frame};
use rune::render::{OFFSCREEN_FORMAT, Offscreen};
use rune::wgpu::{self, util::DeviceExt};

use crate::{GizmoAxis, GizmoMode, HasViewportState, Line, VIEWPORT_KEY, VIEWPORT_SLOT, ViewportState, gizmo_scale};

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const MASK: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SceneUniform {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    flags: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    light_uv: [f32; 2],
    color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    place: [[f32; 4]; 4],
    tint: [f32; 4],
}

impl Instance {
    fn new(place: Mat4, tint: [f32; 4]) -> Self {
        Self { place: place.to_cols_array_2d(), tint }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LineVertex {
    pos: [f32; 3],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PlaceUniform {
    rect: [f32; 4],
    viewport: [f32; 2],
    encoded: f32,
    outline: f32,
    /// The part of the targets the picture fills.
    part: [f32; 2],
    rest: [f32; 2],
}

/// The kinds of surface, in the order they are drawn.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Pass {
    World,
    Model,
    WorldCutout,
    ModelCutout,
    SelfLit,
    Marker,
    Ground,
    Decal,
    Volume,
    WorldBlended,
    ModelBlended,
    SelfLitBlended,
    Additive,
}

const PASSES: [(Pass, &str, Option<wgpu::BlendState>); 13] = {
    let blended = Some(wgpu::BlendState::ALPHA_BLENDING);
    let add = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    [
        (Pass::World, "fs_world", None),
        (Pass::Model, "fs_model", None),
        (Pass::WorldCutout, "fs_world_cutout", None),
        (Pass::ModelCutout, "fs_model_cutout", None),
        (Pass::SelfLit, "fs_self_lit", None),
        (Pass::Marker, "fs_marker", None),
        (Pass::Ground, "fs_ground", blended),
        (Pass::Decal, "fs_decal", blended),
        (Pass::Volume, "fs_volume", blended),
        (Pass::WorldBlended, "fs_world", blended),
        (Pass::ModelBlended, "fs_model", blended),
        (Pass::SelfLitBlended, "fs_self_lit", blended),
        (Pass::Additive, "fs_self_lit", Some(wgpu::BlendState { color: add, alpha: add })),
    ]
};

impl Pass {
    fn of(blend: Blend, self_lit: bool, lightmapped: bool) -> Self {
        match (blend, self_lit, lightmapped) {
            (Blend::Volume, ..) => Pass::Volume,
            (Blend::Additive, ..) => Pass::Additive,
            (Blend::Ground, ..) => Pass::Ground,
            (Blend::Decal, ..) => Pass::Decal,
            (Blend::Translucent, true, _) => Pass::SelfLitBlended,
            (Blend::Translucent, _, true) => Pass::WorldBlended,
            (Blend::Translucent, ..) => Pass::ModelBlended,
            (_, true, _) if blend == Blend::Opaque => Pass::SelfLit,
            (Blend::Cutout, _, true) => Pass::WorldCutout,
            (Blend::Cutout, ..) => Pass::ModelCutout,
            (_, _, true) => Pass::World,
            _ => Pass::Model,
        }
    }
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    batches: Vec<(Pass, Range<u32>, Option<usize>)>,
}

struct Draw {
    pass: Pass,
    mesh: usize,
    vertices: Range<u32>,
    texture: Option<usize>,
    instances: Range<u32>,
}

struct Targets {
    /// How large they are; a picture may fill only the upper left part.
    room: [u32; 2],
    color_ms: wgpu::TextureView,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    mask_ms: wgpu::TextureView,
    mask: wgpu::TextureView,
    copy_group: wgpu::BindGroup,
}

struct Gpu {
    shader: wgpu::ShaderModule,
    scene_buf: wgpu::Buffer,
    scene_group: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    color_sampler: wgpu::Sampler,
    light_sampler: wgpu::Sampler,
    passes: Vec<wgpu::RenderPipeline>,
    mask: wgpu::RenderPipeline,
    gizmo: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    lines_on_top: wgpu::RenderPipeline,
    copy_layout: wgpu::BindGroupLayout,
    copy_sampler: wgpu::Sampler,
    place_buf: wgpu::Buffer,
    copies: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    targets: Targets,
    /// The size of the picture in them.
    size: [u32; 2],
    white: wgpu::BindGroup,
    cube: wgpu::Buffer,
    cone: wgpu::Buffer,
    ring: wgpu::Buffer,
    marks: Vec<wgpu::Buffer>,
    // what is uploaded
    generation: Option<Generation>,
    meshes: Vec<GpuMesh>,
    textures: Vec<wgpu::BindGroup>,
    light: Option<wgpu::BindGroup>,
    // what is drawn
    drawn: Option<(u64, u64, Visibility)>,
    instances: Option<wgpu::Buffer>,
    draws: Vec<Draw>,
    marked: Vec<(usize, Range<u32>)>,
    selected: Vec<(usize, u32)>,
}

/// The shape of a thing without a model, among the numbers of the meshes: this plus its kind.
const MARKS: usize = usize::MAX - 64;

impl Gpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, size: [u32; 2]) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bck view"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let uniform = |label, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let scene_buf = uniform("bck scene", size_of::<SceneUniform>());
        let place_buf = uniform("bck place", size_of::<PlaceUniform>());

        let uniform_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries })
        };
        let scene_layout = layout("bck scene", &[uniform_entry(0)]);
        let texture_layout = layout("bck texture", &[texture_entry(0), sampler_entry(1)]);
        let copy_layout = layout("bck copy", &[texture_entry(0), sampler_entry(1), uniform_entry(2), texture_entry(3)]);
        let scene_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bck scene"),
            layout: &scene_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: scene_buf.as_entire_binding() }],
        });

        let sampler = |address, anisotropy| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: address,
                address_mode_v: address,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: anisotropy,
                ..Default::default()
            })
        };
        let color_sampler = sampler(wgpu::AddressMode::Repeat, 16);
        let light_sampler = sampler(wgpu::AddressMode::ClampToEdge, 1);
        let copy_sampler = sampler(wgpu::AddressMode::ClampToEdge, 1);

        let surface_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bck surfaces"),
            bind_group_layouts: &[Some(&scene_layout), Some(&texture_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bck lines"),
            bind_group_layouts: &[Some(&scene_layout)],
            immediate_size: 0,
        });
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2, 4 => Float32x3],
        };
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Float32x4],
        };
        let line_vertices = wgpu::VertexBufferLayout {
            array_stride: size_of::<LineVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
        };

        struct Look<'a> {
            fragment: &'a str,
            format: wgpu::TextureFormat,
            blend: Option<wgpu::BlendState>,
            line: bool,
            /// `None`: no depth buffer at all; else whether it is tested, written, and the bias.
            depth: Option<(bool, bool, i32)>,
        }
        let pipeline = |look: Look| {
            let surfaces = [Some(vertex_layout.clone()), Some(instance_layout.clone())];
            let lines = [Some(line_vertices.clone())];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(look.fragment),
                layout: Some(if look.line { &line_layout } else { &surface_layout }),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(if look.line { "vs_line" } else { "vs_surface" }),
                    compilation_options: Default::default(),
                    buffers: if look.line { &lines } else { &surfaces },
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(look.fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: look.format,
                        blend: look.blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: if look.line {
                        wgpu::PrimitiveTopology::LineList
                    } else {
                        wgpu::PrimitiveTopology::TriangleList
                    },
                    ..Default::default()
                },
                depth_stencil: look.depth.map(|(test, write, bias)| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(if test {
                        wgpu::CompareFunction::GreaterEqual
                    } else {
                        wgpu::CompareFunction::Always
                    }),
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState {
                        constant: bias,
                        slope_scale: bias.signum() as f32,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };
        let passes = PASSES
            .iter()
            .map(|(pass, fragment, blend)| {
                pipeline(Look {
                    fragment,
                    format: COLOR,
                    blend: *blend,
                    line: false,
                    depth: Some((true, blend.is_none(), match pass {
                        Pass::Decal => 4,
                        Pass::Ground => 1,
                        _ => 0,
                    })),
                })
            })
            .collect();
        let line_look = |test| Look {
            fragment: "fs_line",
            format: COLOR,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            line: true,
            depth: Some((test, false, 0)),
        };
        let mask = pipeline(Look { fragment: "fs_mask", format: MASK, blend: None, line: false, depth: None });
        let gizmo = pipeline(Look {
            fragment: "fs_marker",
            format: COLOR,
            blend: None,
            line: false,
            depth: Some((false, false, 0)),
        });
        let lines = pipeline(line_look(true));
        let lines_on_top = pipeline(line_look(false));

        let white = upload_texture(
            device,
            queue,
            &texture_layout,
            &color_sampler,
            [1, 1],
            &[vec![255; 4]],
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        let targets = Targets::new(device, &copy_layout, &copy_sampler, &place_buf, size);
        Self {
            cube: vertex_buffer(device, &cube()),
            marks: Kind::ALL.iter().map(|k| vertex_buffer(device, &crate::marks::shape(*k))).collect(),
            cone: vertex_buffer(device, &cone()),
            ring: vertex_buffer(device, &ring()),
            shader,
            scene_buf,
            scene_group,
            texture_layout,
            color_sampler,
            light_sampler,
            passes,
            mask,
            gizmo,
            lines,
            lines_on_top,
            copy_layout,
            copy_sampler,
            place_buf,
            copies: HashMap::new(),
            targets,
            size,
            white,
            generation: None,
            meshes: Vec::new(),
            textures: Vec::new(),
            light: None,
            drawn: None,
            instances: None,
            draws: Vec::new(),
            marked: Vec::new(),
            selected: Vec::new(),
        }
    }

    /// Uploads what is new since the last frame.
    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, assets: &Assets) {
        if self.generation != Some(assets.generation) {
            self.generation = Some(assets.generation);
            self.meshes.clear();
            self.textures.clear();
            self.drawn = None;
            self.light = assets.lightmap.as_ref().map(|l| {
                upload_texture(
                    device,
                    queue,
                    &self.texture_layout,
                    &self.light_sampler,
                    [l.width, l.height],
                    std::slice::from_ref(&l.rgba),
                    wgpu::TextureFormat::Rgba8Unorm,
                )
            });
        }
        let packed = device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        for t in &assets.textures[self.textures.len()..] {
            let (t, format) = match t.format {
                VtfFormat::Dxt1 if packed => (Cow::Borrowed(t), wgpu::TextureFormat::Bc1RgbaUnormSrgb),
                VtfFormat::Dxt3 if packed => (Cow::Borrowed(t), wgpu::TextureFormat::Bc2RgbaUnormSrgb),
                VtfFormat::Dxt5 if packed => (Cow::Borrowed(t), wgpu::TextureFormat::Bc3RgbaUnormSrgb),
                VtfFormat::Rgba8888 => (Cow::Borrowed(t), wgpu::TextureFormat::Rgba8UnormSrgb),
                _ => (Cow::Owned(t.unpacked()), wgpu::TextureFormat::Rgba8UnormSrgb),
            };
            self.textures.push(upload_texture(
                device,
                queue,
                &self.texture_layout,
                &self.color_sampler,
                [t.width, t.height],
                &t.mips,
                format,
            ));
        }
        for m in &assets.meshes[self.meshes.len()..] {
            self.meshes.push(upload_mesh(device, m));
        }
    }

    /// Collects what to draw, when something moved or the filters changed.
    fn collect(&mut self, device: &wgpu::Device, scene: &ProjectScene, view: &ViewportState) {
        let key = (scene.entity_generation, scene.assets.meshes.len() as u64, view.show.clone());
        if self.drawn.as_ref() == Some(&key) {
            return;
        }
        self.drawn = Some(key);
        let mut by_mesh: HashMap<usize, Vec<Instance>> = HashMap::new();
        for s in &scene.assets.statics {
            let world = scene.assets.meshes[s.mesh].lightmapped;
            if if world { view.show.world } else { view.show.fixed_props } {
                by_mesh.entry(s.mesh).or_default().push(Instance::new(s.transform, [0.0; 4]));
            }
        }
        let mut chosen: Vec<(usize, Instance)> = Vec::new();
        for (id, ent) in scene.active_entities() {
            let selected = scene.is_selected(id);
            if !scene.is_shown(ent, &view.show, selected) {
                continue;
            }
            let [r, g, b] = ent.kind().color();
            let place = match ent.mesh {
                Some(_) => ent.transform(),
                None => Mat4::from_scale_rotation_translation(Vec3::splat(MARKER_HALF), Quat::IDENTITY, ent.position),
            };
            let solid = ent.mesh.is_some_and(|m| !scene.assets.meshes[m].is_volume());
            let tint = if solid { [1.0, 0.45, 0.05, if selected { 0.03 } else { 0.0 }] } else { [r * r, g * g, b * b, 1.0] };
            let mesh = ent.mesh.unwrap_or(MARKS + ent.kind() as usize);
            by_mesh.entry(mesh).or_default().push(Instance::new(place, tint));
            if selected {
                let strength = if scene.selected() == Some(id) { 1.0 } else { 0.5 };
                chosen.push((mesh, Instance::new(place, [0.0, 0.0, 0.0, strength])));
            }
        }

        let mut meshes: Vec<(usize, Vec<Instance>)> = by_mesh.into_iter().collect();
        meshes.sort_by_key(|m| m.0);
        let mut all: Vec<Instance> = Vec::new();
        self.draws.clear();
        self.marked.clear();
        for (mesh, list) in meshes {
            let instances = all.len() as u32..(all.len() + list.len()) as u32;
            all.extend(list);
            if mesh >= MARKS {
                self.marked.push((mesh - MARKS, instances));
                continue;
            }
            for (pass, vertices, texture) in &self.meshes[mesh].batches {
                self.draws.push(Draw {
                    pass: *pass,
                    mesh,
                    vertices: vertices.clone(),
                    texture: *texture,
                    instances: instances.clone(),
                });
            }
        }
        self.draws.sort_by_key(|d| (d.pass, d.texture, d.mesh));
        self.selected = chosen
            .into_iter()
            .map(|(mesh, instance)| {
                all.push(instance);
                (mesh, all.len() as u32 - 1)
            })
            .collect();
        self.instances = (!all.is_empty()).then(|| buffer(device, &all));
    }

    fn copy_pipeline(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) -> &wgpu::RenderPipeline {
        self.copies.entry(format).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("bck copy"),
                bind_group_layouts: &[Some(&self.copy_layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("bck copy"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some("vs_copy"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some("fs_copy"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        })
    }
}

impl Targets {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        place: &wgpu::Buffer,
        size: [u32; 2],
    ) -> Self {
        let target = |format, samples| {
            let sampled = if samples == 1 { wgpu::TextureUsages::TEXTURE_BINDING } else { wgpu::TextureUsages::empty() };
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("bck target"),
                    size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | sampled,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let (color, mask) = (target(COLOR, 1), target(MASK, 1));
        let copy_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bck copy"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&color) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: place.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&mask) },
            ],
        });
        Self {
            room: size,
            color_ms: target(COLOR, SAMPLES),
            depth: target(DEPTH, SAMPLES),
            mask_ms: target(MASK, SAMPLES),
            color,
            mask,
            copy_group,
        }
    }
}

fn buffer<T: Pod>(device: &wgpu::Device, data: &[T]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(data),
        usage: wgpu::BufferUsages::VERTEX,
    })
}

fn vertex_buffer(device: &wgpu::Device, triangles: &[[Vec3; 2]]) -> wgpu::Buffer {
    let vertices: Vec<Vertex> = triangles
        .iter()
        .map(|[pos, normal]| Vertex {
            pos: pos.to_array(),
            normal: normal.to_array(),
            uv: [0.0; 2],
            light_uv: [0.0; 2],
            color: [1.0; 3],
        })
        .collect();
    buffer(device, &vertices)
}

fn upload_mesh(device: &wgpu::Device, mesh: &Mesh) -> GpuMesh {
    let mut vertices: Vec<Vertex> = mesh
        .vertices
        .iter()
        .map(|v| Vertex {
            pos: v.pos.to_array(),
            normal: v.normal.to_array(),
            uv: v.uv.to_array(),
            light_uv: v.lm_uv.to_array(),
            color: v.color,
        })
        .collect();
    if vertices.is_empty() {
        vertices.push(Vertex::zeroed()); // empty buffers are not allowed
    }
    GpuMesh {
        vertices: buffer(device, &vertices),
        batches: mesh
            .batches
            .iter()
            .map(|b| {
                let m = &b.material;
                (
                    Pass::of(m.blend, m.self_lit, mesh.lightmapped),
                    b.first_vertex..b.first_vertex + b.vertex_count,
                    m.texture,
                )
            })
            .collect(),
    }
}

fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    size: [u32; 2],
    mips: &[Vec<u8>],
    format: wgpu::TextureFormat,
) -> wgpu::BindGroup {
    let extent = |mip: u32| wgpu::Extent3d {
        width: (size[0] >> mip).max(1),
        height: (size[1] >> mip).max(1),
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bck texture"),
        size: extent(0),
        mip_level_count: mips.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let (block, _) = format.block_dimensions();
    let block_bytes = format.block_copy_size(None).unwrap_or(4);
    for (mip, data) in mips.iter().enumerate() {
        let size = extent(mip as u32).physical_size(format); // whole blocks, also for tiny versions
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: mip as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width / block * block_bytes),
                rows_per_image: Some(size.height / block),
            },
            size,
        );
    }
    let view = texture.create_view(&Default::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bck texture"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

/// A cube from -1 to 1. Each entry is a position and a normal.
fn cube() -> Vec<[Vec3; 2]> {
    let mut out = Vec::with_capacity(36);
    for axis in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z] {
        let a = Vec3::new(axis.y, axis.z, axis.x);
        let b = axis.cross(a);
        for (u, v) in [(-1., -1.), (1., -1.), (1., 1.), (-1., -1.), (1., 1.), (-1., 1.)] {
            out.push([axis + a * u + b * v, axis]);
        }
    }
    out
}

fn around(i: usize, n: usize) -> Vec3 {
    let a = i as f32 / n as f32 * std::f32::consts::TAU;
    Vec3::new(a.cos(), a.sin(), 0.0)
}

/// A cone standing on the origin, radius 1, height 1.
fn cone() -> Vec<[Vec3; 2]> {
    let mut out = Vec::new();
    for i in 0..24 {
        let (a, b) = (around(i, 24), around(i + 1, 24));
        let side = ((a + b) * 0.5 + Vec3::Z).normalize();
        out.extend([[a, side], [b, side], [Vec3::Z, side], [b, -Vec3::Z], [a, -Vec3::Z], [Vec3::ZERO, -Vec3::Z]]);
    }
    out
}

/// A thin ring around Z with radius 1.
fn ring() -> Vec<[Vec3; 2]> {
    let point = |i: usize, j: usize| {
        let out = around(i, 72);
        let turn = around(j, 8);
        let normal = out * turn.x + Vec3::Z * turn.y;
        [out + normal * 0.014, normal]
    };
    let mut out = Vec::new();
    for i in 0..72 {
        for j in 0..8 {
            let q = [point(i, j), point(i + 1, j), point(i + 1, j + 1), point(i, j + 1)];
            out.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
        }
    }
    out
}

fn grid_lines(view: &ViewportState, height: f32) -> Vec<Line> {
    // coarser when zoomed out, always in steps of the grid setting
    let mut step = view.grid.max(1.0);
    while view.camera.distance / step > 40.0 {
        step *= 4.0;
    }
    let center = (view.camera.target / (step * 8.0)).round() * step * 8.0;
    let half = 48;
    let reach = half as f32 * step;
    let mut out = Vec::new();
    for i in -half..=half {
        let at = i as f32 * step;
        let strong = i % 8 == 0;
        let shade = if strong { 0.16 } else { 0.07 };
        let fade = 1.0 - (i as f32 / half as f32).abs().powi(2);
        for (axis, along, color) in [(Vec3::X, Vec3::Y, GizmoAxis::Y), (Vec3::Y, Vec3::X, GizmoAxis::X)] {
            let base = axis * (center.dot(axis) + at) + along * center.dot(along) + Vec3::Z * height;
            let main = (center.dot(axis) + at).abs() < 0.01;
            let [r, g, b] = if main { color.color().map(|c| c * 0.6) } else { [shade; 3] };
            out.push(Line { from: base - along * reach, to: base + along * reach, color: [r, g, b, 0.75 * fade] });
        }
    }
    out
}

fn line_buffer(device: &wgpu::Device, lines: &[Line]) -> Option<(wgpu::Buffer, u32)> {
    let vertices: Vec<LineVertex> = lines
        .iter()
        .flat_map(|l| [l.from, l.to].map(|p| LineVertex { pos: p.to_array(), color: l.color }))
        .collect();
    (!vertices.is_empty()).then(|| (buffer(device, &vertices), vertices.len() as u32))
}

/// The gizmo's parts: which shape, how often, and the placements.
fn gizmo_instances(view: &ViewportState, origin: Vec3) -> [Vec<Instance>; 3] {
    let size = gizmo_scale(&view.camera, origin);
    let [mut cubes, mut cones, mut rings] = [const { Vec::new() }; 3];
    for axis in GizmoAxis::ALL {
        let [r, g, b] = if view.active_axis == Some(axis) { [1.0, 0.85, 0.15] } else { axis.color() };
        let tint = [r, g, b, 1.0];
        let turn = axis.from_z();
        let place = |list: &mut Vec<Instance>, scale: Vec3, along: f32| {
            let at = origin + axis.dir() * along * size;
            list.push(Instance::new(Mat4::from_scale_rotation_translation(scale * size, turn, at), tint));
        };
        match view.gizmo {
            GizmoMode::Move => {
                place(&mut cubes, Vec3::new(0.008, 0.008, 0.40), 0.48);
                place(&mut cones, Vec3::new(0.045, 0.045, 0.18), 0.88);
            }
            GizmoMode::Rotate => place(&mut rings, Vec3::ONE, 0.0),
        }
    }
    [cubes, cones, rings]
}

impl Gpu {
    /// Draws the scene into the targets, in the size set by `resize`.
    fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene: &ProjectScene,
        view: &ViewportState,
        handles: bool,
    ) {
        let size = self.size;
        self.upload(device, queue, &scene.assets);
        self.collect(device, scene, view);
        let gpu = &*self;
        let eye = view.camera.eye();
        let baked = view.show_baked_light && gpu.light.is_some();
        let uniform = SceneUniform {
            view_proj: view.camera.view_proj(size[0] as f32 / size[1] as f32).to_cols_array_2d(),
            eye: eye.extend(1.0).to_array(),
            flags: [view.show_textures as u8 as f32, baked as u8 as f32, 0.0, 0.0],
        };
        let active = scene.selected().and_then(|id| scene.get(id)).map(|e| scene.pivot(e));
        let grid = if view.show_grid { grid_lines(view, active.map_or(0.0, |p| p.z)) } else { Vec::new() };
        let grid = line_buffer(device, &grid);
        let mut on_top = view.lines.clone();
        if let Some((origin, axis)) = view.guide {
            let [r, g, b] = axis.color();
            let reach = axis.dir() * 8000.0;
            on_top.push(Line { from: origin - reach, to: origin + reach, color: [r, g, b, 0.9] });
        }
        let on_top = line_buffer(device, &on_top);
        let gizmo = active.filter(|_| handles).map(|p| gizmo_instances(view, p));
        queue.write_buffer(&gpu.scene_buf, 0, bytemuck::bytes_of(&uniform));

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bck scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &gpu.targets.color_ms,
                    depth_slice: None,
                    resolve_target: Some(&gpu.targets.color),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.012, g: 0.012, b: 0.016, a: 1.0 }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gpu.targets.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(0.0, 0.0, size[0] as f32, size[1] as f32, 0.0, 1.0);
            pass.set_bind_group(0, &gpu.scene_group, &[]);
            pass.set_bind_group(1, gpu.light.as_ref().unwrap_or(&gpu.white), &[]);
            pass.set_bind_group(2, &gpu.white, &[]);
            if let Some(instances) = &gpu.instances {
                pass.set_vertex_buffer(1, instances.slice(..));
                for (i, (kind, ..)) in PASSES.iter().enumerate() {
                    pass.set_pipeline(&gpu.passes[i]);
                    if *kind == Pass::Marker {
                        for (kind, instances) in &gpu.marked {
                            let shape = &gpu.marks[*kind];
                            pass.set_vertex_buffer(0, shape.slice(..));
                            pass.draw(0..(shape.size() / size_of::<Vertex>() as u64) as u32, instances.clone());
                        }
                        continue;
                    }
                    let first = gpu.draws.partition_point(|d| d.pass < *kind);
                    for d in gpu.draws[first..].iter().take_while(|d| d.pass == *kind) {
                        let texture = d.texture.and_then(|t| gpu.textures.get(t)).unwrap_or(&gpu.white);
                        pass.set_bind_group(2, texture, &[]);
                        pass.set_vertex_buffer(0, gpu.meshes[d.mesh].vertices.slice(..));
                        pass.draw(d.vertices.clone(), d.instances.clone());
                    }
                }
            }
            for (lines, pipeline) in [(&grid, &gpu.lines), (&on_top, &gpu.lines_on_top)] {
                if let Some((buf, count)) = lines {
                    pass.set_pipeline(pipeline);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..*count, 0..1);
                }
            }
            for (list, mesh) in gizmo.iter().flatten().zip([&gpu.cube, &gpu.cone, &gpu.ring]) {
                if !list.is_empty() {
                    pass.set_pipeline(&gpu.gizmo);
                    pass.set_vertex_buffer(0, mesh.slice(..));
                    pass.set_vertex_buffer(1, buffer(device, list).slice(..));
                    pass.draw(0..(mesh.size() / size_of::<Vertex>() as u64) as u32, 0..list.len() as u32);
                }
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bck selection"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &gpu.targets.mask_ms,
                    depth_slice: None,
                    resolve_target: Some(&gpu.targets.mask),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(0.0, 0.0, size[0] as f32, size[1] as f32, 0.0, 1.0);
            if let Some(instances) = &gpu.instances {
                pass.set_pipeline(&gpu.mask);
                pass.set_bind_group(0, &gpu.scene_group, &[]);
                pass.set_bind_group(1, &gpu.white, &[]);
                pass.set_bind_group(2, &gpu.white, &[]);
                pass.set_vertex_buffer(1, instances.slice(..));
                for (mesh, at) in &gpu.selected {
                    let vertices = if *mesh >= MARKS { &gpu.marks[*mesh - MARKS] } else { &gpu.meshes[*mesh].vertices };
                    pass.set_vertex_buffer(0, vertices.slice(..));
                    pass.draw(0..(vertices.size() / size_of::<Vertex>() as u64) as u32, *at..at + 1);
                }
            }
        }
    }

    /// Sets the size of the picture. The targets are made anew only if they don't have `room`, so
    /// that the 3D view can change its size on every frame while a panel folds.
    fn resize(&mut self, device: &wgpu::Device, size: [u32; 2], room: [u32; 2]) {
        self.size = size;
        let room = [size[0].max(room[0]), size[1].max(room[1])];
        if self.targets.room != room {
            self.targets = Targets::new(device, &self.copy_layout, &self.copy_sampler, &self.place_buf, room);
        }
    }

    fn part(&self) -> [f32; 2] {
        [0, 1].map(|i| self.size[i] as f32 / self.targets.room[i] as f32)
    }
}

/// What is needed to draw, shared by the window and by pictures taken for someone else.
struct Studio {
    /// The window's device; `None` if there is no window.
    key: Option<DeviceKey>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: Gpu,
    /// For scenes that are not in the window; what it loaded last stays for the next picture.
    guest: Option<Gpu>,
}

/// Takes pictures of a scene, whether or not a window shows it.
#[derive(Clone, Default)]
pub struct Painter(Arc<Mutex<Option<Studio>>>);

impl std::fmt::Debug for Painter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Painter")
    }
}

impl Painter {
    fn studio(&self) -> MutexGuard<'_, Option<Studio>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The scene as `view` sees it, as RGBA rows from the top. `other` is for a scene that is not
    /// the one in the window: what the window has loaded then stays.
    pub fn picture(&self, scene: &ProjectScene, view: &ViewportState, size: [u32; 2], other: bool) -> Result<Vec<u8>, String> {
        let size = size.map(|s| s.clamp(64, 4096));
        let mut studio = self.studio();
        if studio.is_none() {
            let own = rune::render::Gpu::try_with_features(rune::render::Gpu::instance(), None, wgpu::Features::empty())?;
            let gpu = Gpu::new(&own.device, &own.queue, size);
            *studio = Some(Studio { key: None, device: own.device.clone(), queue: own.queue.clone(), gpu, guest: None });
        }
        let Some(Studio { device, queue, gpu, guest, .. }) = studio.as_mut() else { return Err("There is no graphics card to draw with.".into()) };
        let gpu = if other { guest.get_or_insert_with(|| Gpu::new(device, queue, size)) } else { gpu };
        let before = (gpu.size, gpu.targets.room);
        gpu.resize(device, size, size);
        let paper = Offscreen::new(device, size[0], size[1]);
        let mut encoder = device.create_command_encoder(&Default::default());
        gpu.draw(device, queue, &mut encoder, scene, view, false);
        let [w, h] = size.map(|s| s as f32);
        let place = PlaceUniform { rect: [0.0, 0.0, w, h], viewport: [w, h], encoded: 1.0, outline: 1.6, part: gpu.part(), rest: [0.0; 2] };
        queue.write_buffer(&gpu.place_buf, 0, bytemuck::bytes_of(&place));
        gpu.copy_pipeline(device, OFFSCREEN_FORMAT);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bck picture"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &paper.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&gpu.copies[&OFFSCREEN_FORMAT]);
            pass.set_bind_group(0, &gpu.targets.copy_group, &[]);
            pass.draw(0..4, 0..1);
        }
        paper.copy(&mut encoder);
        queue.submit([encoder.finish()]);
        let pixels = paper.read(device);
        gpu.resize(device, before.0, before.1);
        Ok(pixels)
    }
}

/// Seconds the picture takes to a new place.
const GLIDE: f32 = 0.32;

/// Draws the 3D view and places it in the interface.
#[derive(Default)]
pub struct ViewportCompositor {
    painter: Painter,
    moving: bool,
}

impl<S: HasViewportState + 'static> Compositor<S> for ViewportCompositor {
    fn render(&mut self, f: &mut Frame<'_, S>) {
        let view = f.rt.state.viewport_mut();
        let keys = view.fly_keys;
        self.moving = view.camera.step_fly(f.dt as f32, &keys);
        self.painter = view.painter.clone();
        if let Some((_, t)) = &mut view.glide {
            *t += (f.dt as f32).min(0.05) / GLIDE;
            if *t >= 1.0 || self.moving {
                view.glide = None;
            }
            self.moving = true;
        }

        let rect = f.rt.presented(VIEWPORT_KEY).map(|(rect, _)| rect);
        if let Some(rect) = rect {
            f.rt.state.viewport_mut().rect = rect;
        }
        let scale = f.rt.env().scale.max(1.0);
        let size = rect.map_or([800, 600], |r| [r[2], r[3]].map(|v| ((v * scale).round() as u32).clamp(64, 8192)));

        let mut studio = self.painter.studio();
        let key = Some(f.device_key());
        if studio.as_ref().is_none_or(|s| s.key != key) {
            let gpu = Gpu::new(f.device, f.queue, size);
            *studio = Some(Studio { key, device: f.device.clone(), queue: f.queue.clone(), gpu, guest: None });
        }
        let Some(Studio { gpu, .. }) = studio.as_mut() else {
            return f.draw_ui();
        };
        gpu.resize(f.device, size, [f.size.0, f.size.1]);
        // only what is seen glides: the camera itself is there already
        let view = f.rt.state.viewport_mut();
        let there = view.glide.as_ref().map(|(from, t)| from.toward(&view.camera, *t)).map(|on_the_way| std::mem::replace(&mut view.camera, on_the_way));
        gpu.draw(f.device, f.queue, f.encoder, f.rt.state.scene(), f.rt.state.viewport(), true);
        if let Some(there) = there {
            f.rt.state.viewport_mut().camera = there;
        }

        let (device, queue, clear) = (f.device, f.queue, f.rt.clear_color());
        f.prepare_ui();
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            if site.mark != VIEWPORT_SLOT {
                return;
            }
            let [x, y, w, h] = site.instance.rect;
            let place = PlaceUniform {
                rect: [x - site.origin[0], y - site.origin[1], w, h],
                viewport: [site.size[0] as f32, site.size[1] as f32],
                encoded: site.srgb_blend as u8 as f32,
                outline: 1.6 * scale,
                part: gpu.part(),
                rest: [0.0; 2],
            };
            queue.write_buffer(&gpu.place_buf, 0, bytemuck::bytes_of(&place));
            gpu.copy_pipeline(device, site.format);
            pass.set_pipeline(&gpu.copies[&site.format]);
            pass.set_bind_group(0, &gpu.targets.copy_group, &[]);
            pass.draw(0..4, 0..1);
        });
    }

    fn release_gpu(&mut self) {
        *self.painter.studio() = None;
    }

    fn animating(&self) -> bool {
        self.moving
    }
}
