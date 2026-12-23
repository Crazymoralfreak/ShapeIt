// Background, infinite grid and axes of the viewport, drawn by one
// full-screen triangle. All positions are relative to the eye so the grid
// stays steady far from the origin; the world is right-handed with Z up.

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
    // x: 1 for the realistic view; y: exposure factor; z: turn of the
    // environment, radians; w: coarsest mip level.
    look: vec4<f32>,
    // x: 1 for a transparent background.
    misc: vec4<f32>,
    // The cutting plane; the grid does not use it.
    section: vec4<f32>,
    // Footprints of the bodies: min x, min y, max x, max y.
    shadows: array<vec4<f32>, 16>,
    // x: the height of the underside; y: 1 where there is a footprint.
    shadow_heights: array<vec4<f32>, 16>,
    // The eye in the grid plane's coordinates; w: 1 off the ground.
    plane_eye: vec4<f32>,
    plane_u: vec4<f32>,
    plane_v: vec4<f32>,
    plane_n: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var env_map: texture_2d<f32>;
@group(0) @binding(2) var env_sampler: sampler;

const PI: f32 = 3.14159265;

fn tonemap(c: vec3<f32>) -> vec3<f32> {
    let x = c * u.look.y;
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.ndc = vec2<f32>(x, y);
    return out;
}

@fragment
fn fs_background(in: VsOut) -> @location(0) vec4<f32> {
    if u.misc.x > 0.5 {
        return vec4<f32>(0.0);
    }
    let t = clamp(in.ndc.y * 0.5 + 0.5, 0.0, 1.0);
    return vec4<f32>(mix(u.bg_bottom.rgb, u.bg_top.rgb, t), 1.0);
}

// How much of a pixel a line of `width` pixels covers at `dist` pixels.
fn coverage(dist: f32, width: f32) -> f32 {
    return clamp(width * 0.5 + 0.5 - dist, 0.0, 1.0);
}

fn grid_level(coord: vec2<f32>, spacing: f32, width: f32) -> f32 {
    let c = coord / spacing;
    let d = max(fwidth(c), vec2<f32>(1e-6));
    let g = abs(fract(c - 0.5) - 0.5) / d;
    return coverage(min(g.x, g.y), width);
}

// `src` with alpha `a` over `dst`, colours not premultiplied.
fn over(dst: vec4<f32>, src: vec3<f32>, a: f32) -> vec4<f32> {
    let out_a = a + dst.a * (1.0 - a);
    if out_a <= 0.0 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>((src * a + dst.rgb * dst.a * (1.0 - a)) / out_a, out_a);
}

fn depth_of(p: vec3<f32>) -> f32 {
    let clip = u.view_proj * vec4<f32>(p, 1.0);
    return clamp(clip.z / clip.w, 0.0, 1.0);
}

// How dark the ground is at `world`: each body shades its footprint, more
// softly and more faintly the higher it hangs.
fn shadow_at(world: vec2<f32>) -> f32 {
    var shade = 0.0;
    for (var i = 0; i < 16; i++) {
        if u.shadow_heights[i].y < 0.5 {
            continue;
        }
        let r = u.shadows[i];
        let half = max((r.zw - r.xy) * 0.5, vec2<f32>(1e-3));
        let size = max(half.x, half.y);
        let height = u.shadow_heights[i].x;
        let soft = size * 0.25 + height * 0.6;
        let q = abs(world - (r.xy + r.zw) * 0.5) - half;
        let outside = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0);
        let cover = 1.0 - smoothstep(-soft, soft, outside);
        shade = max(shade, cover * 0.3 / (1.0 + height / size));
    }
    return shade;
}

fn in_plane(p: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(p, u.plane_u.xyz), dot(p, u.plane_v.xyz), dot(p, u.plane_n.xyz));
}

fn out_of_plane(p: vec3<f32>) -> vec3<f32> {
    return u.plane_u.xyz * p.x + u.plane_v.xyz * p.y + u.plane_n.xyz * p.z;
}

struct FsOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs_grid(in: VsOut) -> FsOut {
    let near_h = u.inv_view_proj * vec4<f32>(in.ndc, 0.0, 1.0);
    let far_h = u.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let near_w = near_h.xyz / near_h.w;
    let far_w = far_h.xyz / far_h.w;
    // Turned into the plane's coordinates, where the plane is z = 0.
    let near = in_plane(near_w);
    let dir = normalize(in_plane(far_w - near_w));
    let eye = u.plane_eye.xyz;
    let ground = u.plane_eye.w < 0.5;

    // The plane z = 0 lies at z = -eye.z relative to the eye.
    let dz = select(dir.z, 1e-9, abs(dir.z) < 1e-9);
    let t = (-eye.z - near.z) / dz;
    let hit = near + dir * t;

    let high = u.pixel.w > 0.5;
    let line_w = select(1.0, 2.0, high) * u.pixel.z;
    let axis_w = select(1.5, 3.0, high) * u.pixel.z;

    // Derivatives first, while control flow is uniform.
    let coord = u.grid_origin.xy + hit.xy;
    let s = u.grid.x;
    let minor = grid_level(coord, s, line_w);
    let mid = grid_level(coord, s * 10.0, line_w);
    let major = grid_level(coord, s * 100.0, line_w);
    let world = eye.xy + hit.xy;
    let wd = max(fwidth(world), vec2<f32>(1e-6));
    let ax = coverage(abs(world.y) / wd.y, axis_w);
    let ay = coverage(abs(world.x) / wd.x, axis_w);

    // The Z axis: closest approach of the view ray and the line x = y = 0.
    let w0 = near - vec3<f32>(-eye.x, -eye.y, 0.0);
    let b = dir.z;
    let d = dot(dir, w0);
    let e = w0.z;
    let den = max(1.0 - b * b, 1e-9);
    let along_ray = (b * e - d) / den;
    let along_axis = (e - b * d) / den;
    let z_point = near + dir * along_ray;
    let z_gap = length(w0 + dir * along_ray - vec3<f32>(0.0, 0.0, along_axis));
    let depth = max(dot(z_point, in_plane(u.forward.xyz)), 0.0);
    let pixel_world = max(u.pixel.x * depth + u.pixel.y, 1e-12);
    let az = coverage(z_gap / pixel_world, axis_w)
        * select(0.0, 1.0, along_ray > 0.0)
        * select(0.45, 1.0, along_axis >= 0.0)
        * select(0.0, 1.0, ground);

    let plane = t > 0.0 && abs(dir.z) > 1e-6;
    let spread = length(hit.xy - u.grid_origin.zw);
    let fade = (1.0 - smoothstep(u.grid.z, u.grid.w, spread))
        * smoothstep(0.0, 0.06, abs(dir.z))
        * select(0.0, 1.0, plane);

    var color = vec4<f32>(0.0);
    if plane && ground {
        color.a = shadow_at(world);
    }
    color = over(color, u.grid_minor.rgb, minor * (1.0 - u.grid.y) * fade);
    color = over(color, mix(u.grid_major.rgb, u.grid_minor.rgb, u.grid.y), mid * fade);
    color = over(color, u.grid_major.rgb, major * fade);
    color = over(color, u.axis_x.rgb, ax * fade * select(0.45, 1.0, world.x >= 0.0));
    color = over(color, u.axis_y.rgb, ay * fade * select(0.45, 1.0, world.y >= 0.0));

    var out: FsOut;
    if !plane || along_ray < t {
        color = over(color, u.axis_z.rgb, az);
    } else {
        color = over(vec4<f32>(u.axis_z.rgb, az), color.rgb, color.a);
    }
    out.color = color;
    if plane {
        // A hair nearer, so a face the plane lies on does not fight it.
        out.depth = depth_of(out_of_plane(hit) * select(0.9995, 1.0, ground));
    } else if az > 0.0 {
        out.depth = depth_of(out_of_plane(z_point));
    } else {
        out.depth = 1.0;
    }
    return out;
}
