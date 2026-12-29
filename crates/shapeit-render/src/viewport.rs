//! The viewport drawn into a texture: the window shows it as an image, and
//! without a window the same texture is read back into pixels.

use std::collections::HashMap;
use std::ops::Range;

use egui::Color32;
use egui_wgpu::wgpu;
use glam::{DVec3, Mat4};

use crate::camera::{Camera, Projection};
use crate::env::EnvImage;

/// The texture the viewport is drawn into: sRGB, so the shader blends in
/// linear colour.
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// How egui sees the same texture: egui expects colours that are already
/// gamma-encoded in a plain `Rgba8Unorm` texture.
pub const DISPLAY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Samples of a pixel: what smooths the edges.
const SAMPLES: u32 = 4;

/// Colours and line weights of the viewport, from the theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub background_top: Color32,
    pub background_bottom: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    pub axis_x: Color32,
    pub axis_y: Color32,
    pub axis_z: Color32,
    /// Thicker lines.
    pub high_contrast: bool,
    /// Materials lit by the environment, without the grid (plan phase 9);
    /// otherwise the even light of modelling.
    pub realistic: bool,
    /// Exposure of the realistic view, stops.
    pub exposure: f32,
    /// Turn of the environment about Z, degrees.
    pub rotation: f32,
    /// Changes whenever the environment given to `set_environment` does.
    pub environment: u64,
    /// A transparent background and no grid: for pictures.
    pub transparent: bool,
}

/// What a frame shows; a frame is drawn again only when this changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    pub camera: Camera,
    pub style: Style,
    /// Size in physical pixels.
    pub width: u32,
    pub height: u32,
    pub pixels_per_point: f32,
    /// Changes whenever the meshes given to `set_meshes` change.
    pub content: u64,
    /// A plane that cuts the bodies open.
    pub section: Option<Section>,
    /// Soft shadows on the ground under the bodies: the footprint as
    /// min x, min y, max x, max y, and the height of its underside.
    pub shadows: [Option<[f64; 5]>; SHADOWS],
    /// The plane the grid lies on; the ground without one.
    pub plane: Option<GridPlane>,
}

/// A plane for the grid, in world millimetres: a point of it and its two
/// directions, unit and square to each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridPlane {
    pub origin: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
}

/// How many bodies cast a shadow at once.
pub const SHADOWS: usize = 16;

/// Everything on the far side of the plane is left out: where
/// `point · normal > offset`, in world millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub normal: [f64; 3],
    pub offset: f64,
}

/// A vertex of a body mesh: world millimetres, a unit normal and a linear
/// colour with alpha. Edge vertices use the same layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub colour: [f32; 4],
    /// The material besides its colour: metallic, roughness, texture and
    /// the texture's scale in millimetres (see `shapeit_materials::Look`).
    pub look: [f32; 4],
}

/// The look of a vertex without a material: a matte plastic.
pub const PLAIN_LOOK: [f32; 4] = [0.0, 0.5, 0.0, 1.0];

/// The mesh of one body as the viewport draws it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    /// Three per triangle.
    pub indices: Vec<u32>,
    /// Edge segments: two vertices each.
    pub edges: Vec<Vertex>,
    /// Seen through: drawn last, over the grid, without hiding what is
    /// behind it (the old body while a proposal is compared).
    pub ghost: bool,
}

/// How one body is drawn: which stretches of its triangles and edge
/// vertices, and in what colour. The vertices stay on the graphics card as
/// they were uploaded; a pick or a theme changes only this.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paint {
    /// The number the body was uploaded under.
    pub body: u64,
    /// Seen through, like [`MeshData::ghost`].
    pub ghost: bool,
    /// Stretches of indices; a colour given takes the place of the
    /// vertices' own.
    pub faces: Vec<(Range<u32>, Option<[f32; 4]>)>,
    /// Stretches of edge vertices, coloured the same way.
    pub edges: Vec<(Range<u32>, Option<[f32; 4]>)>,
}

/// Bodies shown moved by one matrix (columns), by the ids they were
/// uploaded with.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub bodies: Vec<u64>,
    pub matrix: [[f32; 4]; 4],
}

/// How a face is filled besides its colour: comparisons tell new from
/// changed and removed by pattern too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pattern {
    #[default]
    Plain,
    Hatched,
    CrossHatched,
}

/// `colour` with `pattern`, as the body shader reads it from the alpha.
pub fn patterned(mut colour: [f32; 4], pattern: Pattern) -> [f32; 4] {
    colour[3] = colour[3].clamp(0.0, 1.0)
        + match pattern {
            Pattern::Plain => 0.0,
            Pattern::Hatched => 2.0,
            Pattern::CrossHatched => 4.0,
        };
    colour
}

/// A colour of the theme as the body shader wants it: linear, with alpha.
pub fn linear_colour(c: Color32) -> [f32; 4] {
    let [r, g, b, _] = linear(c);
    [r, g, b, f32::from(c.a()) / 255.0]
}

struct GpuBody {
    /// The vertices, the indices and how many indices; none for a body of
    /// edges only.
    faces: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
    edges: Option<(wgpu::Buffer, u32)>,
}

/// One stretch of one body in one colour.
struct Draw {
    body: u64,
    range: Range<u32>,
    /// Its colour among the tints.
    tint: u32,
}

/// What the last paint asks to draw.
struct Plan {
    solid: Vec<Draw>,
    edges: Vec<Draw>,
    ghosts: Vec<Draw>,
    /// The colours, read once per draw.
    tints: wgpu::Buffer,
}

/// The matrix of a body that stays where it was built.
const IDENTITY: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// The tint that leaves the vertices' own colour.
const OWN: [f32; 4] = [0.0, 0.0, 0.0, -1.0];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    inv_view_proj: [f32; 16],
    view_proj: [f32; 16],
    eye: [f32; 4],
    grid_origin: [f32; 4],
    forward: [f32; 4],
    pixel: [f32; 4],
    grid: [f32; 4],
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    grid_minor: [f32; 4],
    grid_major: [f32; 4],
    axis_x: [f32; 4],
    axis_y: [f32; 4],
    axis_z: [f32; 4],
    /// x: 1 for the realistic view; y: the exposure as a factor; z: the
    /// environment's turn, radians; w: the coarsest mip level.
    look: [f32; 4],
    /// x: 1 for a transparent background.
    misc: [f32; 4],
    /// xyz: the normal of the cutting plane, zero without one; w: its
    /// offset.
    section: [f32; 4],
    /// The footprint of each shadow.
    shadows: [[f32; 4]; SHADOWS],
    /// x: its height above the ground; y: 1 where there is a shadow.
    shadow_heights: [[f32; 4]; SHADOWS],
    /// The eye as the grid's plane sees it; w: 1 when the grid is not on
    /// the ground.
    plane_eye: [f32; 4],
    /// The directions of the plane: along it twice and off it.
    plane_u: [f32; 4],
    plane_v: [f32; 4],
    plane_n: [f32; 4],
}

fn linear(c: Color32) -> [f32; 4] {
    fn channel(v: u8) -> f32 {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    [channel(c.r()), channel(c.g()), channel(c.b()), 1.0]
}

/// The closest the finest grid lines come, in points, before they are gone.
const GRID_MIN_POINTS: f64 = 6.0;

/// The finest grid spacing for a camera, and how far it has faded. Its
/// lines are between 6 and 60 points apart and fade out as they close in;
/// every level is ten times the one below.
pub fn grid_spacing(camera: &Camera, height_points: f64) -> (f64, f64) {
    let raw = (camera.units_per_point(height_points) * GRID_MIN_POINTS).max(1e-9);
    let level = raw.log10();
    let floor = level.floor();
    (10f64.powf(floor + 1.0), level - floor)
}

fn uniforms(scene: &Scene, max_mip: f32) -> Uniforms {
    let camera = &scene.camera;
    let width = f64::from(scene.width.max(1));
    let height = f64::from(scene.height.max(1));
    let ppp = f64::from(scene.pixels_per_point.max(0.1));
    let aspect = width / height;
    let rotated = camera.projection_matrix(aspect) * camera.view_rotation();
    let view_proj: Mat4 = rotated.as_mat4();
    let inv_view_proj: Mat4 = rotated.inverse().as_mat4();
    let eye = camera.eye();
    let (spacing, faded) = grid_spacing(camera, height / ppp);
    let period = spacing * 1000.0;
    let target = camera.target - eye;
    let forward = -camera.back();
    let pixel = match camera.projection {
        Projection::Perspective { fov_y } => [(2.0 * (fov_y / 2.0).tan() / height) as f32, 0.0],
        Projection::Orthographic => [0.0, (camera.view_height() / height) as f32],
    };
    let reach = camera.distance.max(camera.view_height());
    let s = &scene.style;
    // The grid is worked out in the coordinates of its plane.
    let (at, u, v) = scene.plane.map_or((DVec3::ZERO, DVec3::X, DVec3::Y), |p| {
        (
            DVec3::from_array(p.origin),
            DVec3::from_array(p.u),
            DVec3::from_array(p.v),
        )
    });
    let n = u.cross(v).normalize_or_zero();
    let local = |p: DVec3| DVec3::new(p.dot(u), p.dot(v), p.dot(n));
    let plane_eye = local(eye - at);
    let plane_target = local(target);
    // A direction of the plane takes the colour of the axis it runs most
    // along.
    let axis_colour = |d: DVec3| {
        let d = d.abs();
        if d.x >= d.y && d.x >= d.z {
            linear(s.axis_x)
        } else if d.y >= d.z {
            linear(s.axis_y)
        } else {
            linear(s.axis_z)
        }
    };
    let narrow = |d: DVec3, w: f64| [d.x as f32, d.y as f32, d.z as f32, w as f32];
    Uniforms {
        inv_view_proj: inv_view_proj.to_cols_array(),
        view_proj: view_proj.to_cols_array(),
        eye: [eye.x as f32, eye.y as f32, eye.z as f32, 0.0],
        grid_origin: [
            plane_eye.x.rem_euclid(period) as f32,
            plane_eye.y.rem_euclid(period) as f32,
            plane_target.x as f32,
            plane_target.y as f32,
        ],
        forward: [forward.x as f32, forward.y as f32, forward.z as f32, 0.0],
        pixel: [
            pixel[0],
            pixel[1],
            ppp as f32,
            if s.high_contrast { 1.0 } else { 0.0 },
        ],
        grid: [
            spacing as f32,
            faded as f32,
            (reach * 3.0) as f32,
            (reach * 12.0) as f32,
        ],
        bg_top: linear(s.background_top),
        bg_bottom: linear(s.background_bottom),
        grid_minor: linear(s.grid_minor),
        grid_major: linear(s.grid_major),
        axis_x: axis_colour(u),
        axis_y: axis_colour(v),
        axis_z: linear(s.axis_z),
        look: [
            if s.realistic { 1.0 } else { 0.0 },
            2f32.powf(s.exposure.clamp(-10.0, 10.0)),
            s.rotation.to_radians(),
            max_mip,
        ],
        misc: [if s.transparent { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
        section: scene.section.map_or([0.0; 4], |s| {
            let [x, y, z] = s.normal;
            [x as f32, y as f32, z as f32, s.offset as f32]
        }),
        shadows: scene.shadows.map(|s| {
            s.map_or([0.0; 4], |[x0, y0, x1, y1, _]| {
                [x0 as f32, y0 as f32, x1 as f32, y1 as f32]
            })
        }),
        shadow_heights: scene
            .shadows
            .map(|s| s.map_or([0.0; 4], |[.., h]| [h.max(0.0) as f32, 1.0, 0.0, 0.0])),
        plane_eye: narrow(plane_eye, f64::from(u8::from(scene.plane.is_some()))),
        plane_u: narrow(u, 0.0),
        plane_v: narrow(v, 0.0),
        plane_n: narrow(n, 0.0),
    }
}

struct Target {
    width: u32,
    height: u32,
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    display_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    samples_view: wgpu::TextureView,
}

/// Draws the viewport into a texture of its own.
pub struct Viewport {
    background: wgpu::RenderPipeline,
    grid: wgpu::RenderPipeline,
    faces: wgpu::RenderPipeline,
    ghosts: wgpu::RenderPipeline,
    edges: wgpu::RenderPipeline,
    bodies: HashMap<u64, GpuBody>,
    plan: Option<Plan>,
    /// The body shown elsewhere than it was built, and where.
    moved: Option<Moved>,
    stay: wgpu::Buffer,
    go: wgpu::Buffer,
    uniforms: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    bind_group: wgpu::BindGroup,
    /// The coarsest mip level of the environment.
    max_mip: f32,
    target: Option<Target>,
    drawn: Option<Scene>,
    /// Changes whenever the texture is made anew, so the window knows to
    /// hand the new one to egui.
    generation: u64,
}

impl Viewport {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shapeit-grid"),
            source: wgpu::ShaderSource::Wgsl(include_str!("grid.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shapeit-grid"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shapeit-environment"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shapeit-grid"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Until an environment is given: an even grey light.
        let plain = EnvImage {
            width: 4,
            height: 2,
            texels: vec![[0.5, 0.5, 0.5]; 8],
        };
        let (environment, max_mip) = environment_texture(device, &plain, None);
        let bind_group = bind_group(device, &layout, &uniforms, &environment, &sampler);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shapeit-grid"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline =
            |entry: &str, blend: Option<wgpu::BlendState>, depth: wgpu::DepthStencilState| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs"),
                        buffers: &[],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: Some(depth),
                    multisample: multisample(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(entry),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: COLOR_FORMAT,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let background = pipeline(
            "fs_background",
            None,
            wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            },
        );
        // Drawn after solid bodies, on a sketch's plane, the grid is hidden
        // behind them and seen through where they are not.
        let grid = pipeline(
            "fs_grid",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            },
        );
        let body_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shapeit-body"),
            source: wgpu::ShaderSource::Wgsl(include_str!("body.wgsl").into()),
        });
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3,
                1 => Float32x3,
                2 => Float32x4,
                3 => Float32x4
            ],
        };
        let tint_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<[f32; 4]>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![4 => Float32x4],
        };
        // One matrix for a whole draw: stride 0 reads the same for every
        // instance, whatever tint its number picks.
        let place_layout = wgpu::VertexBufferLayout {
            array_stride: 0,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                5 => Float32x4,
                6 => Float32x4,
                7 => Float32x4,
                8 => Float32x4
            ],
        };
        let place = |matrix: &[[f32; 4]; 4]| {
            use wgpu::util::DeviceExt;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("shapeit-place"),
                contents: bytemuck::cast_slice(matrix),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            })
        };
        let (stay, go) = (place(&IDENTITY), place(&IDENTITY));
        let body_pipeline = |entry: &str,
                             topology: wgpu::PrimitiveTopology,
                             bias: wgpu::DepthBiasState,
                             depth_write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &body_module,
                    entry_point: Some("vs_body"),
                    buffers: &[
                        Some(vertex_layout.clone()),
                        Some(tint_layout.clone()),
                        Some(place_layout.clone()),
                    ],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias,
                }),
                multisample: multisample(),
                fragment: Some(wgpu::FragmentState {
                    module: &body_module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // Faces are pushed back a little so their own edges, at the same
        // depth, are drawn over them.
        let faces = body_pipeline(
            "fs_body",
            wgpu::PrimitiveTopology::TriangleList,
            wgpu::DepthBiasState {
                constant: 2,
                slope_scale: 1.0,
                clamp: 0.0,
            },
            true,
        );
        let ghosts = body_pipeline(
            "fs_body",
            wgpu::PrimitiveTopology::TriangleList,
            wgpu::DepthBiasState::default(),
            false,
        );
        let edges = body_pipeline(
            "fs_edge",
            wgpu::PrimitiveTopology::LineList,
            wgpu::DepthBiasState::default(),
            true,
        );
        Self {
            background,
            grid,
            faces,
            ghosts,
            edges,
            bodies: HashMap::new(),
            plan: None,
            moved: None,
            stay,
            go,
            uniforms,
            layout,
            sampler,
            bind_group,
            max_mip,
            target: None,
            drawn: None,
            generation: 0,
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Replaces the lighting environment of the realistic view. Change
    /// `Style::environment` with it so the next frame is drawn again.
    pub fn set_environment(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, env: &EnvImage) {
        let (texture, max_mip) = environment_texture(device, env, Some(queue));
        self.bind_group = bind_group(
            device,
            &self.layout,
            &self.uniforms,
            &texture,
            &self.sampler,
        );
        self.max_mip = max_mip;
        self.drawn = None;
    }

    /// The texture of the last frame, as egui should be given it.
    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.target.as_ref().map(|t| &t.display_view)
    }

    pub fn texture(&self) -> Option<&wgpu::Texture> {
        self.target.as_ref().map(|t| &t.color)
    }

    /// Replaces the meshes drawn. Bump `Scene::content` with it so the next
    /// frame is drawn again.
    pub fn set_meshes(&mut self, device: &wgpu::Device, meshes: &[MeshData]) {
        self.bodies.clear();
        let mut paints = Vec::new();
        for (body, mesh) in (0u64..).zip(meshes) {
            self.upload(device, body, &mesh.vertices, &mesh.indices, &mesh.edges);
            paints.push(Paint {
                body,
                ghost: mesh.ghost,
                faces: vec![(0..mesh.indices.len() as u32, None)],
                edges: vec![(0..mesh.edges.len() as u32, None)],
            });
        }
        self.paint(device, &paints);
    }

    /// Puts the vertices of one body on the graphics card, in place of
    /// what it had under the same number. [`Self::paint`] says what of it
    /// is drawn.
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        body: u64,
        vertices: &[Vertex],
        indices: &[u32],
        edges: &[Vertex],
    ) {
        let buffer = |label: &str, contents: &[u8], usage: wgpu::BufferUsages| {
            use wgpu::util::DeviceExt;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let faces = (!indices.is_empty()).then(|| {
            (
                buffer(
                    "shapeit-vertices",
                    bytemuck::cast_slice(vertices),
                    wgpu::BufferUsages::VERTEX,
                ),
                buffer(
                    "shapeit-indices",
                    bytemuck::cast_slice(indices),
                    wgpu::BufferUsages::INDEX,
                ),
                indices.len() as u32,
            )
        });
        let edges = (!edges.is_empty()).then(|| {
            (
                buffer(
                    "shapeit-edges",
                    bytemuck::cast_slice(edges),
                    wgpu::BufferUsages::VERTEX,
                ),
                edges.len() as u32,
            )
        });
        self.bodies.insert(body, GpuBody { faces, edges });
        self.drawn = None;
    }

    /// Shows some bodies moved, for a drag to be seen before the model is
    /// made anew; `None` puts every body where it was built.
    pub fn set_moved(&mut self, queue: &wgpu::Queue, moved: Option<Moved>) {
        if self.moved == moved {
            return;
        }
        if let Some(moved) = &moved {
            queue.write_buffer(&self.go, 0, bytemuck::cast_slice(&moved.matrix));
        }
        self.moved = moved;
        self.drawn = None;
    }

    /// The matrix `body` is drawn with.
    fn place(&self, body: u64) -> wgpu::BufferSlice<'_> {
        match &self.moved {
            Some(moved) if moved.bodies.contains(&body) => self.go.slice(..),
            _ => self.stay.slice(..),
        }
    }

    /// Forgets the bodies `keep` says no to.
    pub fn retain(&mut self, keep: impl Fn(u64) -> bool) {
        self.bodies.retain(|&body, _| keep(body));
    }

    /// What to draw of the bodies uploaded, and in what colours.
    pub fn paint(&mut self, device: &wgpu::Device, paints: &[Paint]) {
        let mut tints = vec![OWN];
        let mut tint = |colour: Option<[f32; 4]>| match colour {
            None => 0,
            Some(c) => {
                // Few colours are in use at once.
                let at = tints.iter().position(|t| *t == c).unwrap_or_else(|| {
                    tints.push(c);
                    tints.len() - 1
                });
                at as u32
            }
        };
        let (mut solid, mut edges, mut ghosts) = (Vec::new(), Vec::new(), Vec::new());
        for paint in paints {
            let Some(body) = self.bodies.get(&paint.body) else {
                continue;
            };
            let count = body.faces.as_ref().map_or(0, |f| f.2);
            for (range, colour) in &paint.faces {
                let range = range.start.min(count)..range.end.min(count);
                if range.is_empty() {
                    continue;
                }
                let into = if paint.ghost { &mut ghosts } else { &mut solid };
                into.push(Draw {
                    body: paint.body,
                    range,
                    tint: tint(*colour),
                });
            }
            let count = body.edges.as_ref().map_or(0, |e| e.1);
            for (range, colour) in &paint.edges {
                let range = range.start.min(count)..range.end.min(count);
                if !range.is_empty() {
                    edges.push(Draw {
                        body: paint.body,
                        range,
                        tint: tint(*colour),
                    });
                }
            }
        }
        use wgpu::util::DeviceExt;
        let tints = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("shapeit-tints"),
            contents: bytemuck::cast_slice(&tints),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.plan = Some(Plan {
            solid,
            edges,
            ghosts,
            tints,
        });
        self.drawn = None;
    }

    fn ensure_target(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if self
            .target
            .as_ref()
            .is_some_and(|t| t.width == width && t.height == height)
        {
            return;
        }
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shapeit-viewport"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[DISPLAY_FORMAT],
        });
        let samples = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shapeit-viewport-samples"),
            size,
            mip_level_count: 1,
            sample_count: SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shapeit-viewport-depth"),
            size,
            mip_level_count: 1,
            sample_count: SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        self.target = Some(Target {
            width,
            height,
            color_view: color.create_view(&wgpu::TextureViewDescriptor::default()),
            display_view: color.create_view(&wgpu::TextureViewDescriptor {
                format: Some(DISPLAY_FORMAT),
                ..Default::default()
            }),
            depth_view: depth.create_view(&wgpu::TextureViewDescriptor::default()),
            samples_view: samples.create_view(&wgpu::TextureViewDescriptor::default()),
            color,
        });
        self.generation += 1;
        self.drawn = None;
    }

    /// Draws `scene` unless the texture already shows it. Returns whether
    /// anything was drawn.
    pub fn render(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene) -> bool {
        let width = scene
            .width
            .clamp(1, device.limits().max_texture_dimension_2d);
        let height = scene
            .height
            .clamp(1, device.limits().max_texture_dimension_2d);
        self.ensure_target(device, width, height);
        if self.drawn.as_ref() == Some(scene) {
            return false;
        }
        let Some(target) = &self.target else {
            return false;
        };
        queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&uniforms(scene, self.max_mip)),
        );
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("shapeit-viewport"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shapeit-viewport"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.samples_view,
                    resolve_target: Some(&target.color_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.background);
            pass.draw(0..3, 0..1);
            let grid = !scene.style.realistic && !scene.style.transparent;
            // The floor grid goes under the bodies, so that what stands below
            // the floor is not ruled over. The grid of a sketch's plane lies
            // on a face and is drawn after them.
            let under = scene.plane.is_none() || scene.section.is_some();
            if grid && under {
                pass.set_pipeline(&self.grid);
                pass.draw(0..3, 0..1);
            }
            if let Some(plan) = &self.plan {
                pass.set_vertex_buffer(1, plan.tints.slice(..));
                pass.set_pipeline(&self.faces);
                self.draw_faces(&mut pass, &plan.solid);
                pass.set_pipeline(&self.edges);
                for draw in &plan.edges {
                    if let Some((buffer, _)) =
                        self.bodies.get(&draw.body).and_then(|b| b.edges.as_ref())
                    {
                        pass.set_vertex_buffer(0, buffer.slice(..));
                        pass.set_vertex_buffer(2, self.place(draw.body));
                        pass.draw(draw.range.clone(), draw.tint..draw.tint + 1);
                    }
                }
            }
            if grid && !under {
                pass.set_pipeline(&self.grid);
                pass.draw(0..3, 0..1);
            }
            if let Some(plan) = &self.plan
                && !plan.ghosts.is_empty()
            {
                pass.set_vertex_buffer(1, plan.tints.slice(..));
                pass.set_pipeline(&self.ghosts);
                self.draw_faces(&mut pass, &plan.ghosts);
            }
        }
        queue.submit([encoder.finish()]);
        self.drawn = Some(*scene);
        true
    }

    fn draw_faces(&self, pass: &mut wgpu::RenderPass<'_>, draws: &[Draw]) {
        let mut bound = None;
        for draw in draws {
            let Some((vertices, indices, _)) =
                self.bodies.get(&draw.body).and_then(|b| b.faces.as_ref())
            else {
                continue;
            };
            if bound != Some(draw.body) {
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_vertex_buffer(2, self.place(draw.body));
                bound = Some(draw.body);
            }
            pass.draw_indexed(draw.range.clone(), 0, draw.tint..draw.tint + 1);
        }
    }
}

fn multisample() -> wgpu::MultisampleState {
    wgpu::MultisampleState {
        count: SAMPLES,
        ..Default::default()
    }
}

/// A texture holding `env` and its mips, and the coarsest mip level.
/// Without a queue the texels are not written: wgpu clears a new texture,
/// so the placeholder of a new viewport is black until an environment is
/// given.
fn environment_texture(
    device: &wgpu::Device,
    env: &EnvImage,
    queue: Option<&wgpu::Queue>,
) -> (wgpu::Texture, f32) {
    let chain = crate::env::mips(env);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shapeit-environment"),
        size: wgpu::Extent3d {
            width: env.width,
            height: env.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: chain.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgb9e5Ufloat,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let write = |queue: &wgpu::Queue| {
        for (level, (w, h, texels)) in chain.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(texels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(*h),
                },
                wgpu::Extent3d {
                    width: *w,
                    height: *h,
                    depth_or_array_layers: 1,
                },
            );
        }
    };
    if let Some(queue) = queue {
        write(queue);
    }
    (texture, (chain.len() as f32 - 1.0).max(0.0))
}

fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    environment: &wgpu::Texture,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let view = environment.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("shapeit-viewport"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// Why an image could not be drawn without a window.
#[derive(Debug)]
pub enum RenderError {
    NoAdapter,
    Device(String),
    Readback(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::NoAdapter => write!(f, "no graphics adapter, not even a software one"),
            RenderError::Device(e) => write!(f, "the graphics device could not be opened: {e}"),
            RenderError::Readback(e) => write!(f, "the image could not be read back: {e}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// A graphics device without a window, for `viewport_image` and tests. A
/// software adapter is taken when there is no other.
pub struct Headless {
    device: wgpu::Device,
    queue: wgpu::Queue,
    viewport: Viewport,
}

impl Headless {
    pub fn new() -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: crate::backends(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: None,
            apply_limit_buckets: false,
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: true,
                compatible_surface: None,
                apply_limit_buckets: false,
            }))
        })
        .map_err(|_| RenderError::NoAdapter)?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("shapeit-headless"),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| RenderError::Device(e.to_string()))?;
        let viewport = Viewport::new(&device);
        Ok(Self {
            device,
            queue,
            viewport,
        })
    }

    /// Replaces the meshes drawn, like [`Viewport::set_meshes`].
    pub fn set_meshes(&mut self, meshes: &[MeshData]) {
        self.viewport.set_meshes(&self.device, meshes);
    }

    /// Replaces the environment, like [`Viewport::set_environment`].
    pub fn set_environment(&mut self, env: &EnvImage) {
        self.viewport
            .set_environment(&self.device, &self.queue, env);
    }

    /// Draws `scene` and returns its pixels as sRGB RGBA rows, top first.
    pub fn image(&mut self, scene: &Scene) -> Result<Vec<u8>, RenderError> {
        self.viewport.render(&self.device, &self.queue, scene);
        let Some(texture) = self.viewport.texture() else {
            return Err(RenderError::Readback("no texture".into()));
        };
        let (width, height) = (texture.width(), texture.height());
        let unpadded = width * 4;
        let padded = unpadded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shapeit-readback"),
            size: u64::from(padded) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            texture.size(),
        );
        let submission = self.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            })
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        receiver
            .recv()
            .map_err(|e| RenderError::Readback(e.to_string()))?
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        let mapped = slice
            .get_mapped_range()
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        let mut pixels = Vec::with_capacity((unpadded * height) as usize);
        for row in mapped.chunks(padded as usize) {
            pixels.extend_from_slice(&row[..unpadded as usize]);
        }
        Ok(pixels)
    }
}

/// The world point at the centre of a scene: the camera target.
pub fn centre(scene: &Scene) -> DVec3 {
    scene.camera.target
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::camera::StandardView;

    fn style() -> Style {
        Style {
            background_top: Color32::from_rgb(200, 210, 220),
            background_bottom: Color32::from_rgb(100, 110, 120),
            grid_minor: Color32::from_rgb(150, 150, 150),
            grid_major: Color32::from_rgb(60, 60, 60),
            axis_x: Color32::from_rgb(220, 30, 30),
            axis_y: Color32::from_rgb(30, 160, 30),
            axis_z: Color32::from_rgb(30, 60, 220),
            high_contrast: false,
            realistic: false,
            exposure: 0.0,
            rotation: 0.0,
            environment: 0,
            transparent: false,
        }
    }

    #[test]
    fn grid_spacing_follows_zoom_in_powers_of_ten() {
        let mut camera = Camera::default();
        let (s1, f1) = grid_spacing(&camera, 600.0);
        assert!((s1.log10() - s1.log10().round()).abs() < 1e-9);
        assert!((0.0..1.0).contains(&f1));
        camera.distance *= 10.0;
        let (s2, f2) = grid_spacing(&camera, 600.0);
        assert!((s2 / s1 - 10.0).abs() < 1e-6, "{s1} {s2}");
        assert!((f1 - f2).abs() < 1e-9);
    }

    fn pixel(image: &[u8], width: u32, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * width + x) * 4) as usize;
        [image[i], image[i + 1], image[i + 2]]
    }

    #[test]
    fn draws_a_body_over_the_grid() {
        let Some((_one_at_a_time, mut gpu)) = headless() else {
            return;
        };
        let (w, h) = (160, 120);
        let mut camera = Camera::default();
        camera.set_view(StandardView::Top);
        let green = [0.0, 1.0, 0.0, 1.0];
        let corner = |x: f32, y: f32| Vertex {
            position: [x, y, 1.0],
            normal: [0.0, 0.0, 1.0],
            colour: green,
            look: PLAIN_LOOK,
        };
        // A square around the origin, above the grid.
        let square = MeshData {
            vertices: vec![
                corner(-30.0, -30.0),
                corner(30.0, -30.0),
                corner(30.0, 30.0),
                corner(-30.0, 30.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            edges: Vec::new(),
            ghost: false,
        };
        gpu.set_meshes(&[square]);
        let scene = Scene {
            plane: None,
            shadows: Default::default(),
            camera,
            style: style(),
            width: w,
            height: h,
            pixels_per_point: 1.0,
            content: 1,
            section: None,
        };
        let image = gpu.image(&scene).unwrap();
        // The square hides the axes and the grid at the centre, lit from
        // the camera.
        let centre = pixel(&image, w, w / 2 + 3, h / 2 + 3);
        assert!(
            centre[1] > 200 && centre[0] < 40 && centre[2] < 40,
            "{centre:?}"
        );
        // Outside it the axis still shows.
        let far = pixel(&image, w, w - 4, h / 2);
        assert!(far[1] < 200 || far[0] > 40, "{far:?}");
    }

    #[test]
    fn a_body_is_repainted_without_being_uploaded_again() {
        let Some((_one, mut gpu)) = headless() else {
            return;
        };
        let camera = Camera::default();
        let at = camera.target;
        let (right, up) = camera.right_up();
        let (right, up) = (right * 20.0, up * 20.0);
        let corners = [
            at - right - up,
            at + right - up,
            at + right + up,
            at - right + up,
        ];
        let normal = camera.back().as_vec3().to_array();
        let vertices: Vec<Vertex> = corners
            .iter()
            .map(|p| Vertex {
                position: p.as_vec3().to_array(),
                normal,
                colour: [1.0, 0.0, 0.0, 1.0],
                look: PLAIN_LOOK,
            })
            .collect();
        let (w, h) = (64, 64);
        let scene = Scene {
            plane: None,
            shadows: Default::default(),
            camera,
            style: style(),
            width: w,
            height: h,
            pixels_per_point: 1.0,
            content: 1,
            section: None,
        };
        gpu.viewport
            .upload(&gpu.device, 7, &vertices, &[0, 1, 2, 0, 2, 3], &[]);
        let mut centre = |colour, content| {
            let paint = Paint {
                body: 7,
                faces: vec![(0..6, colour)],
                ..Paint::default()
            };
            gpu.viewport.paint(&gpu.device, &[paint]);
            let image = gpu.image(&Scene { content, ..scene }).unwrap();
            pixel(&image, w, w / 2, h / 2)
        };
        let [r, g, _] = centre(None, 1);
        assert!(r > 100 && g < 40, "{r} {g}");
        let [r, g, _] = centre(Some([0.0, 1.0, 0.0, 1.0]), 2);
        assert!(g > 100 && r < 40, "{r} {g}");
    }

    #[test]
    fn a_ghost_in_front_lets_the_body_behind_show_through() {
        let Some((_one_at_a_time, mut gpu)) = headless() else {
            return;
        };
        let (w, h) = (160, 120);
        let mut camera = Camera::default();
        camera.set_view(StandardView::Top);
        let square = |z: f32, colour: [f32; 4], ghost: bool| {
            let corner = |x: f32, y: f32| Vertex {
                position: [x, y, z],
                normal: [0.0, 0.0, 1.0],
                colour,
                look: PLAIN_LOOK,
            };
            MeshData {
                vertices: vec![
                    corner(-30.0, -30.0),
                    corner(30.0, -30.0),
                    corner(30.0, 30.0),
                    corner(-30.0, 30.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
                edges: Vec::new(),
                ghost,
            }
        };
        // A red ghost above a green body: listed first, drawn last.
        gpu.set_meshes(&[
            square(5.0, [1.0, 0.0, 0.0, 0.5], true),
            square(1.0, [0.0, 1.0, 0.0, 1.0], false),
        ]);
        let scene = Scene {
            plane: None,
            shadows: Default::default(),
            camera,
            style: style(),
            width: w,
            height: h,
            pixels_per_point: 1.0,
            content: 1,
            section: None,
        };
        let image = gpu.image(&scene).unwrap();
        let centre = pixel(&image, w, w / 2 + 3, h / 2 + 3);
        assert!(
            centre[0] > 100 && centre[1] > 100 && centre[2] < 60,
            "{centre:?}"
        );
    }

    #[test]
    fn a_hatched_face_has_stripes() {
        let Some((_one_at_a_time, mut gpu)) = headless() else {
            return;
        };
        let (w, h) = (160, 120);
        let mut camera = Camera::default();
        camera.set_view(StandardView::Top);
        let colour = patterned([0.0, 0.0, 1.0, 1.0], Pattern::Hatched);
        let corner = |x: f32, y: f32| Vertex {
            position: [x, y, 1.0],
            normal: [0.0, 0.0, 1.0],
            colour,
            look: PLAIN_LOOK,
        };
        gpu.set_meshes(&[MeshData {
            vertices: vec![
                corner(-30.0, -30.0),
                corner(30.0, -30.0),
                corner(30.0, 30.0),
                corner(-30.0, 30.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            edges: Vec::new(),
            ghost: false,
        }]);
        let scene = Scene {
            plane: None,
            shadows: Default::default(),
            camera,
            style: style(),
            width: w,
            height: h,
            pixels_per_point: 1.0,
            content: 1,
            section: None,
        };
        let image = gpu.image(&scene).unwrap();
        let row: Vec<u8> = (w / 2 - 8..w / 2 + 8)
            .map(|x| pixel(&image, w, x, h / 2)[2])
            .collect();
        let (lo, hi) = (row.iter().min().unwrap(), row.iter().max().unwrap());
        assert!(
            *hi > 150 && u32::from(*lo) * 4 < u32::from(*hi) * 3,
            "{row:?}"
        );
    }

    /// Tests draw one at a time: the software adapter of the Windows ARM64
    /// runners crashes when several devices draw at once.
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn headless() -> Option<(std::sync::MutexGuard<'static, ()>, Headless)> {
        let lock = GPU
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match Headless::new() {
            Ok(h) => Some((lock, h)),
            Err(e) => {
                // Machines without any adapter cannot run this test; CI
                // runners have a software one.
                eprintln!("skipped: {e}");
                None
            }
        }
    }

    #[test]
    fn draws_background_axes_and_grid() {
        let Some((_one_at_a_time, mut gpu)) = headless() else {
            return;
        };
        let (w, h) = (160, 120);
        let mut camera = Camera::default();
        camera.set_view(StandardView::Top);
        let scene = Scene {
            plane: None,
            shadows: Default::default(),
            camera,
            style: style(),
            width: w,
            height: h,
            pixels_per_point: 1.0,
            content: 0,
            section: None,
        };
        let image = gpu.image(&scene).unwrap();
        assert_eq!(image.len(), (w * h * 4) as usize);

        // Seen from the top, the X axis runs right from the centre.
        let x_axis = pixel(&image, w, w / 2 + 30, h / 2);
        assert!(x_axis[0] > 150 && x_axis[1] < 90, "{x_axis:?}");
        // The Y axis runs up from the centre.
        let y_axis = pixel(&image, w, w / 2, h / 2 - 30);
        assert!(y_axis[1] > 120 && y_axis[0] < 90, "{y_axis:?}");
        // Somewhere between the lines the background shows.
        let mut background = 0;
        for x in (w / 2 + 3)..(w / 2 + 40) {
            let p = pixel(&image, w, x, h / 2 + 7);
            if p[0] > 110 && p[0] < 215 && p[0].abs_diff(p[2]) > 5 {
                background += 1;
            }
        }
        assert!(background > 0);
    }

    #[test]
    fn the_same_scene_is_not_drawn_twice() {
        let Some((_one_at_a_time, mut gpu)) = headless() else {
            return;
        };
        let scene = Scene {
            plane: None,
            shadows: Default::default(),
            camera: Camera::default(),
            style: style(),
            width: 64,
            height: 48,
            pixels_per_point: 1.0,
            content: 0,
            section: None,
        };
        assert!(gpu.viewport.render(&gpu.device, &gpu.queue, &scene));
        assert!(!gpu.viewport.render(&gpu.device, &gpu.queue, &scene));
        let generation = gpu.viewport.generation();
        let bigger = Scene { width: 80, ..scene };
        assert!(gpu.viewport.render(&gpu.device, &gpu.queue, &bigger));
        assert_ne!(gpu.viewport.generation(), generation);
    }

    #[test]
    fn far_from_the_origin_the_grid_stays_put() {
        let Some((_one_at_a_time, mut gpu)) = headless() else {
            return;
        };
        let (w, h) = (96, 64);
        let mut camera = Camera::default();
        camera.set_view(StandardView::Top);
        camera.distance = 200.0;
        let near = Scene {
            plane: None,
            shadows: Default::default(),
            camera,
            style: style(),
            width: w,
            height: h,
            pixels_per_point: 1.0,
            content: 0,
            section: None,
        };
        let a = gpu.image(&near).unwrap();
        // Move by a whole number of the largest grid period: the grid looks
        // the same, but the axes are far away.
        let mut far = near;
        let (spacing, _) = grid_spacing(&camera, f64::from(h));
        far.camera.target = DVec3::new(spacing * 1000.0 * 1000.0, spacing * 1000.0 * 2000.0, 0.0);
        let b = gpu.image(&far).unwrap();
        let mut same = 0;
        let mut total = 0;
        for y in 0..h {
            for x in 0..w {
                if x.abs_diff(w / 2) < 4 || y.abs_diff(h / 2) < 4 {
                    continue; // where the axes were
                }
                total += 1;
                let (p, q) = (pixel(&a, w, x, y), pixel(&b, w, x, y));
                if p.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= 24) {
                    same += 1;
                }
            }
        }
        assert!(same * 10 >= total * 9, "{same} of {total}");
    }

    #[test]
    fn a_section_leaves_out_what_is_beyond_the_plane() {
        let Ok(mut headless) = Headless::new() else {
            return;
        };
        // A square facing up, seen from above.
        let vertex = |x: f32, y: f32| Vertex {
            position: [x, y, 1.0],
            normal: [0.0, 0.0, 1.0],
            colour: [1.0, 0.0, 0.0, 1.0],
            look: PLAIN_LOOK,
        };
        headless.set_meshes(&[MeshData {
            vertices: vec![
                vertex(-50.0, -50.0),
                vertex(50.0, -50.0),
                vertex(50.0, 50.0),
                vertex(-50.0, 50.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            edges: Vec::new(),
            ghost: false,
        }]);
        let mut camera = Camera::default();
        camera.set_view(StandardView::Top);
        camera.frame(DVec3::ZERO, 30.0);
        let mut scene = Scene {
            plane: None,
            shadows: Default::default(),
            camera,
            style: style(),
            width: 64,
            height: 64,
            pixels_per_point: 1.0,
            content: 1,
            section: None,
        };
        let red = |pixels: &[u8]| {
            pixels
                .chunks(4)
                .filter(|p| p[0] > p[1].saturating_add(60))
                .count()
        };
        let whole = red(&headless.image(&scene).unwrap());
        scene.section = Some(Section {
            normal: [1.0, 0.0, 0.0],
            offset: 0.0,
        });
        let half = red(&headless.image(&scene).unwrap());
        assert!(whole > 3000, "{whole}");
        assert!(
            half > whole / 3 && half < whole * 2 / 3,
            "{half} of {whole}"
        );
    }
}
