// The 3D view: map geometry with baked light, models, decals and trigger volumes (all placed by an
// instance matrix), marker boxes, lines, the selection mask, and the copy into the window.

struct Scene {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    // x: textures on, y: baked light on
    flags: vec4<f32>,
}
@group(0) @binding(0) var<uniform> scene: Scene;
@group(1) @binding(0) var light_tex: texture_2d<f32>;
@group(1) @binding(1) var light_sampler: sampler;
@group(2) @binding(0) var color_tex: texture_2d<f32>;
@group(2) @binding(1) var color_sampler: sampler;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) light_uv: vec2<f32>,
    @location(4) color: vec3<f32>,
    @location(5) m0: vec4<f32>,
    @location(6) m1: vec4<f32>,
    @location(7) m2: vec4<f32>,
    @location(8) m3: vec4<f32>,
    // rgb: tint, a: how strong
    @location(9) tint: vec4<f32>,
}

struct Surface {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) light_uv: vec2<f32>,
    @location(3) color: vec3<f32>,
    @location(4) tint: vec4<f32>,
    @location(5) world: vec3<f32>,
}

@vertex
fn vs_surface(in: VertexIn) -> Surface {
    let place = mat4x4<f32>(in.m0, in.m1, in.m2, in.m3);
    let world = place * vec4<f32>(in.pos, 1.0);
    var out: Surface;
    out.clip = scene.view_proj * world;
    out.normal = (place * vec4<f32>(in.normal, 0.0)).xyz;
    out.uv = in.uv;
    out.light_uv = in.light_uv;
    out.color = in.color;
    out.tint = in.tint;
    out.world = world.xyz;
    return out;
}

// Light for things without baked light: a key light from above, a weak fill, sky and ground.
fn studio_light(normal: vec3<f32>) -> vec3<f32> {
    let n = normalize(normal);
    let key = max(dot(n, normalize(vec3<f32>(0.45, -0.45, 0.8))), 0.0);
    let fill = max(dot(n, normalize(vec3<f32>(-0.6, 0.5, 0.25))), 0.0);
    let sky = mix(vec3<f32>(0.22, 0.21, 0.25), vec3<f32>(0.44, 0.43, 0.48), n.z * 0.5 + 0.5);
    return sky + key * vec3<f32>(0.76, 0.72, 0.68) + fill * vec3<f32>(0.22, 0.24, 0.32);
}

fn baked_light(uv: vec2<f32>) -> vec3<f32> {
    let packed = textureSample(light_tex, light_sampler, uv).rgb;
    return pow(packed, vec3<f32>(2.2)) * 2.0 + vec3<f32>(0.045);
}

fn tinted(color: vec3<f32>, tint: vec4<f32>) -> vec3<f32> {
    return mix(color, tint.rgb, tint.a);
}

fn albedo(in: Surface, sampled: vec3<f32>) -> vec3<f32> {
    return mix(in.color * in.color, sampled, scene.flags.x);
}

@fragment
fn fs_world(in: Surface) -> @location(0) vec4<f32> {
    let t = textureSample(color_tex, color_sampler, in.uv);
    let light = mix(studio_light(in.normal), baked_light(in.light_uv), scene.flags.y);
    return vec4<f32>(tinted(albedo(in, t.rgb) * light, in.tint), t.a);
}

// the second texture of ground: its share is in the color
@fragment
fn fs_ground(in: Surface) -> @location(0) vec4<f32> {
    let t = textureSample(color_tex, color_sampler, in.uv);
    let light = mix(studio_light(in.normal), baked_light(in.light_uv), scene.flags.y);
    return vec4<f32>(tinted(t.rgb * light, in.tint), in.color.r * scene.flags.x);
}

@fragment
fn fs_world_cutout(in: Surface) -> @location(0) vec4<f32> {
    let t = textureSample(color_tex, color_sampler, in.uv);
    let light = mix(studio_light(in.normal), baked_light(in.light_uv), scene.flags.y);
    if scene.flags.x > 0.5 && t.a < 0.5 { discard; }
    return vec4<f32>(tinted(albedo(in, t.rgb) * light, in.tint), 1.0);
}

@fragment
fn fs_model(in: Surface) -> @location(0) vec4<f32> {
    let t = textureSample(color_tex, color_sampler, in.uv);
    return vec4<f32>(tinted(albedo(in, t.rgb) * studio_light(in.normal), in.tint), t.a);
}

@fragment
fn fs_model_cutout(in: Surface) -> @location(0) vec4<f32> {
    let t = textureSample(color_tex, color_sampler, in.uv);
    if scene.flags.x > 0.5 && t.a < 0.5 { discard; }
    return vec4<f32>(tinted(albedo(in, t.rgb) * studio_light(in.normal), in.tint), 1.0);
}

@fragment
fn fs_self_lit(in: Surface) -> @location(0) vec4<f32> {
    let t = textureSample(color_tex, color_sampler, in.uv);
    return vec4<f32>(tinted(albedo(in, t.rgb), in.tint), t.a);
}

@fragment
fn fs_decal(in: Surface) -> @location(0) vec4<f32> {
    let t = textureSample(color_tex, color_sampler, in.uv);
    return vec4<f32>(tinted(albedo(in, t.rgb) * 0.75, in.tint), t.a);
}

@fragment
fn fs_volume(in: Surface) -> @location(0) vec4<f32> {
    let facing = abs(dot(normalize(in.normal), normalize(scene.eye.xyz - in.world)));
    return vec4<f32>(in.tint.rgb, 0.09 + 0.12 * (1.0 - facing));
}

@fragment
fn fs_marker(in: Surface) -> @location(0) vec4<f32> {
    return vec4<f32>(in.tint.rgb * (studio_light(in.normal) * 0.8 + 0.15), 1.0);
}

@fragment
fn fs_mask(in: Surface) -> @location(0) vec4<f32> {
    return vec4<f32>(in.tint.a, 0.0, 0.0, 1.0);
}

struct LineIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
}
struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
}

@vertex
fn vs_line(in: LineIn) -> LineOut {
    return LineOut(scene.view_proj * vec4<f32>(in.pos, 1.0), in.color);
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    return in.color;
}

// --- Copy into the window, with an outline around the selection ---

struct Place {
    rect: vec4<f32>,
    viewport: vec2<f32>,
    encoded: f32,
    outline: f32,
    // the part of the texture the picture fills
    part: vec2<f32>,
    rest: vec2<f32>,
}
@group(0) @binding(0) var view_tex: texture_2d<f32>;
@group(0) @binding(1) var view_sampler: sampler;
@group(0) @binding(2) var<uniform> place: Place;
@group(0) @binding(3) var mask_tex: texture_2d<f32>;

struct CopyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_copy(@builtin(vertex_index) i: u32) -> CopyOut {
    let corner = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    let at = (place.rect.xy + corner * place.rect.zw) / place.viewport * 2.0 - 1.0;
    return CopyOut(vec4<f32>(at.x, -at.y, 0.0, 1.0), corner * place.part);
}

@fragment
fn fs_copy(in: CopyOut) -> @location(0) vec4<f32> {
    var color = textureSampleLevel(view_tex, view_sampler, in.uv, 0.0).rgb;
    let texel = place.outline / vec2<f32>(textureDimensions(mask_tex));
    let inside = textureSampleLevel(mask_tex, view_sampler, in.uv, 0.0).r;
    var near = 0.0;
    for (var i = 0; i < 8; i++) {
        let a = f32(i) * 0.785398;
        near = max(near, textureSampleLevel(mask_tex, view_sampler, in.uv + vec2<f32>(cos(a), sin(a)) * texel, 0.0).r);
    }
    // the active entity is written as 1, the rest of the selection as 0.5
    let edge = clamp((near - inside) * 2.0, 0.0, 1.0);
    let line = mix(vec3<f32>(0.75, 0.22, 0.02), vec3<f32>(1.0, 0.50, 0.06), step(0.75, near));
    color = mix(color, line, edge);
    let srgb = pow(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(select(color, srgb, place.encoded > 0.5), 1.0);
}
