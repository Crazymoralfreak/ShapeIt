// Bodies of the viewport: shaded faces and their edges. Positions are
// world millimetres, drawn relative to the eye like the grid.

struct Uniforms {
    // Clip to eye-relative world, and back.
    inv_view_proj: mat4x4<f32>,
    view_proj: mat4x4<f32>,
    // xyz: the eye in world coordinates.
    eye: vec4<f32>,
    // xy: the eye's x and y modulo the grid period; zw: the camera target
    // relative to the eye.
    grid_origin: vec4<f32>,
    // xyz: the direction the camera looks in.
    forward: vec4<f32>,
    // x: world size of a pixel per unit of depth (perspective); y: constant
    // world size of a pixel (orthographic); z: pixels per point; w: 1 for
    // high contrast.
    pixel: vec4<f32>,
    // x: spacing of the finest grid level; y: how far that level has faded
    // (0..1); z, w: distances where the grid starts and ends fading out.
    grid: vec4<f32>,
    bg_top: vec4<f32>,
    bg_bottom: vec4<f32>,
    grid_minor: vec4<f32>,
    grid_major: vec4<f32>,
    axis_x: vec4<f32>,
    axis_y: vec4<f32>,
    axis_z: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) colour: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) colour: vec4<f32>,
};

@vertex
fn vs_body(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip = u.view_proj * vec4<f32>(in.position - u.eye.xyz, 1.0);
    out.normal = in.normal;
    out.colour = in.colour;
    return out;
}

// A light at the camera and a soft sky above: every face the camera sees is
// lit, and faces looking up are a little brighter than those looking down,
// so shapes read without shadows.
@fragment
fn fs_body(in: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var n = normalize(in.normal);
    if !front {
        n = -n;
    }
    let toward_eye = -u.forward.xyz;
    let head = max(dot(n, toward_eye), 0.0);
    let sky = 0.5 + 0.5 * n.z;
    let light = 0.30 + 0.55 * head + 0.15 * sky;
    // Alpha carries a pattern: 0..1 plain, 2..3 hatched, 4..5 cross-hatched
    // (comparisons must not rest on colour alone).
    let pattern = floor(in.colour.a / 2.0);
    let alpha = in.colour.a - 2.0 * pattern;
    var shade = 1.0;
    if pattern >= 1.0 {
        let period = 8.0 * u.pixel.z;
        let along = fract((in.clip.x + in.clip.y) / period) < 0.3;
        let across = pattern >= 2.0 && fract((in.clip.x - in.clip.y) / period) < 0.3;
        if along || across {
            shade = 0.45;
        }
    }
    return vec4<f32>(in.colour.rgb * light * shade, alpha);
}

@fragment
fn fs_edge(in: VertexOut) -> @location(0) vec4<f32> {
    return in.colour;
}
