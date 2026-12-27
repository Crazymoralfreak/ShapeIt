// Bodies of the viewport: shaded faces and their edges. Positions are
// world millimetres, drawn relative to the eye like the grid.
//
// Two lights: the even light of modelling, where only a material's colour
// shows, and the realistic view (plan phase 9), where metals reflect the
// environment, rough surfaces blur it and the shader draws the material's
// texture.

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
    // xyz: the normal of the cutting plane, zero without one; w: offset.
    section: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var env_map: texture_2d<f32>;
@group(0) @binding(2) var env_sampler: sampler;

const PI: f32 = 3.14159265;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) colour: vec4<f32>,
    // Metallic, roughness, texture, texture scale (mm).
    @location(3) material: vec4<f32>,
    // One per draw: a colour in place of the vertex's, or none (alpha < 0).
    @location(4) tint: vec4<f32>,
    // Where the body stands while it is dragged: its columns, the identity
    // for the others.
    @location(5) place_x: vec4<f32>,
    @location(6) place_y: vec4<f32>,
    @location(7) place_z: vec4<f32>,
    @location(8) place_w: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) colour: vec4<f32>,
    @location(2) world: vec3<f32>,
    @location(3) material: vec4<f32>,
};

@vertex
fn vs_body(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    let place = mat4x4<f32>(in.place_x, in.place_y, in.place_z, in.place_w);
    let position = (place * vec4<f32>(in.position, 1.0)).xyz;
    out.clip = u.view_proj * vec4<f32>(position - u.eye.xyz, 1.0);
    // Moved, turned or grown alike all ways: the normals only turn.
    out.normal = (place * vec4<f32>(in.normal, 0.0)).xyz;
    out.colour = in.colour;
    if in.tint.a >= 0.0 {
        out.colour = in.tint;
    }
    out.world = position;
    out.material = in.material;
    return out;
}

fn environment(d: vec3<f32>, lod: f32) -> vec3<f32> {
    let n = normalize(d);
    let u_ = atan2(n.y, n.x) / (2.0 * PI) + 0.5 - u.look.z / (2.0 * PI);
    let v_ = acos(clamp(n.z, -1.0, 1.0)) / PI;
    return textureSampleLevel(env_map, env_sampler, vec2<f32>(u_, v_), lod).rgb;
}

fn tonemap(c: vec3<f32>) -> vec3<f32> {
    let x = c * u.look.y;
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = mix(hash3(i), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), w.x);
    let b = mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), w.x);
    let c = mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), w.x);
    let d = mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), w.x);
    return mix(mix(a, b, w.y), mix(c, d, w.y), w.z);
}

fn fbm(p: vec3<f32>) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var k = 0; k < 4; k = k + 1) {
        v = v + a * noise3(q);
        q = q * 2.03;
        a = a * 0.5;
    }
    return v;
}

// Two coordinates on the face: the world plane the normal is closest to.
fn plane(w: vec3<f32>, n: vec3<f32>) -> vec2<f32> {
    let a = abs(n);
    if a.z >= a.x && a.z >= a.y {
        return w.xy;
    }
    if a.x >= a.y {
        return w.yz;
    }
    return w.xz;
}

struct Surface {
    colour: vec3<f32>,
    roughness: f32,
    normal: vec3<f32>,
};

// The material's texture over its colour.
fn textured(base: vec3<f32>, roughness: f32, n: vec3<f32>, w: vec3<f32>, kind: f32, scale: f32) -> Surface {
    var s: Surface;
    s.colour = base;
    s.roughness = roughness;
    s.normal = n;
    let k = i32(kind + 0.5);
    if k == 1 {
        // Brushed: fine streaks along the face's direction nearest X.
        var t = vec3<f32>(1.0, 0.0, 0.0) - n * n.x;
        if dot(t, t) < 0.01 {
            t = vec3<f32>(0.0, 1.0, 0.0) - n * n.y;
        }
        t = normalize(t);
        let b = cross(n, t);
        let v = noise3(vec3<f32>(dot(w, t) * 0.02 / scale, dot(w, b) * 8.0 / scale, 0.5));
        s.colour = base * (0.93 + 0.14 * v);
        s.roughness = roughness * (0.75 + 0.5 * v);
    } else if k == 2 {
        // Wood: rings round the X axis, wavy, with fine grain along it.
        let r = length(w.yz) / scale + 1.6 * fbm(w * 0.08 / scale) + w.x * 0.004 / scale;
        let ring = pow(abs(sin(r * PI)), 5.0);
        let grain = noise3(vec3<f32>(w.x * 0.03 / scale, w.y * 3.0 / scale, w.z * 3.0 / scale));
        s.colour = mix(base, base * 0.62, ring * 0.75) * (0.9 + 0.2 * grain);
        s.roughness = clamp(roughness + 0.08 * ring, 0.02, 1.0);
    } else if k == 3 {
        // Grain: speckles of stone, concrete or cast metal.
        let f = fbm(w * 1.5 / scale);
        let speck = step(0.78, noise3(w * 7.0 / scale));
        s.colour = base * (0.82 + 0.36 * f - 0.18 * speck);
        s.roughness = clamp(roughness * (0.85 + 0.3 * f), 0.02, 1.0);
    } else if k == 4 {
        // Print layers: ridges along Z on the walls.
        let layer = fract(w.z / scale);
        let side = 1.0 - abs(n.z);
        let ridge = (0.5 - layer) * 0.5 * side;
        s.normal = normalize(n + vec3<f32>(0.0, 0.0, ridge));
        s.colour = base * (0.95 + 0.1 * smoothstep(0.0, 0.3, layer) * smoothstep(1.0, 0.7, layer));
    } else if k == 5 {
        // Carbon: a twill weave of tows, alternately across and along.
        let uv = plane(w, n) / scale;
        let cell = floor(uv);
        let f = fract(uv);
        let across = (i32(cell.x + cell.y) & 1) == 0;
        var stripe = sin(f.y * PI);
        if across {
            stripe = sin(f.x * PI);
        }
        s.colour = base * (0.55 + 0.7 * stripe);
        s.roughness = clamp(roughness * (0.6 + 0.6 * (1.0 - stripe)), 0.02, 1.0);
    }
    return s;
}

// The split-sum approximation of the environment's specular reflection
// (Karis): how much of the reflected light a surface of `roughness` sends
// back at `n_dot_v`.
fn env_brdf(f0: vec3<f32>, roughness: f32, n_dot_v: f32) -> vec3<f32> {
    let c0 = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let r = roughness * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * n_dot_v)) * r.x + r.y;
    let ab = vec2<f32>(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y;
}

fn realistic(in: VertexOut, n_in: vec3<f32>, colour: vec3<f32>, alpha: f32) -> vec4<f32> {
    let m = in.material;
    let s = textured(colour, max(m.y, 0.02), n_in, in.world, m.z, max(m.w, 0.01));
    let n = s.normal;
    let v = normalize(u.eye.xyz - in.world);
    let n_dot_v = max(dot(n, v), 1e-3);
    let metallic = clamp(m.x, 0.0, 1.0);
    let f0 = mix(vec3<f32>(0.04), s.colour, metallic);
    let r = reflect(-v, n);
    // Perceptual roughness to the mip level, linear: sqrt blurred the
    // softboxes of the studio away on anything but a mirror.
    let lod = clamp(s.roughness * u.look.w * 0.85, 0.0, u.look.w);
    let specular = environment(r, lod) * env_brdf(f0, s.roughness, n_dot_v);
    let irradiance = environment(n, max(u.look.w - 1.0, 0.0));
    let diffuse = irradiance * s.colour * (1.0 - metallic);
    var out = diffuse + specular;
    // Glass: more opaque at grazing angles, as its reflection grows.
    var a = alpha;
    if alpha < 0.999 {
        let fresnel = pow(1.0 - n_dot_v, 5.0);
        a = mix(alpha, 1.0, fresnel);
        out = out + specular * 0.5;
    }
    return vec4<f32>(tonemap(out), a);
}

fn cut_away(world: vec3<f32>) -> bool {
    let n = u.section.xyz;
    return any(n != vec3<f32>(0.0)) && dot(world, n) > u.section.w;
}

// A light at the camera and a soft sky above: every face the camera sees is
// lit, and faces looking up are a little brighter than those looking down,
// so shapes read without shadows.
@fragment
fn fs_body(in: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if cut_away(in.world) {
        discard;
    }
    // Inside a body cut open: the back of its far wall stands for the cut
    // surface, flat and striped.
    if !front && any(u.section.xyz != vec3<f32>(0.0)) {
        let stripe = fract((in.clip.x - in.clip.y) / (7.0 * u.pixel.z)) < 0.2;
        let shade = select(0.55, 0.35, stripe);
        return vec4<f32>(in.colour.rgb * shade, 1.0);
    }
    var n = normalize(in.normal);
    if !front {
        n = -n;
    }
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
    if u.look.x > 0.5 {
        let lit = realistic(in, n, in.colour.rgb, alpha);
        return vec4<f32>(lit.rgb * shade, lit.a);
    }
    let toward_eye = -u.forward.xyz;
    let head = max(dot(n, toward_eye), 0.0);
    let sky = 0.5 + 0.5 * n.z;
    let light = 0.30 + 0.55 * head + 0.15 * sky;
    return vec4<f32>(in.colour.rgb * light * shade, alpha);
}

@fragment
fn fs_edge(in: VertexOut) -> @location(0) vec4<f32> {
    if cut_away(in.world) {
        discard;
    }
    return in.colour;
}
