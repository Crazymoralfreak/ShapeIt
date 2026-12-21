//! `shapeit serve`: the window without a screen, shown in a browser.
//!
//! The window is drawn into a texture on the graphics card, read back and
//! sent as PNG frames over a WebSocket; the browser sends back the pointer
//! and the keyboard. With every frame goes a mirror of the window's
//! accessibility tree, laid over the picture, so assistive technologies and
//! browser tests (Playwright, axe) find what the window shows.
//!
//! It listens on 127.0.0.1 only. A random secret in the address guards the
//! page and the socket, and requests from other sites are refused by their
//! `Origin` and `Host` headers (DNS rebinding). To watch it from another
//! computer, forward the port over SSH.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::egui::accesskit;
use eframe::egui_wgpu::{self, wgpu};
use serde::Deserialize;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::{Message, WebSocket};

use crate::{ShapeItApp, Startup, language_of};

const PAGE: &str = include_str!("../serve/index.html");
const SCRIPT: &str = include_str!("../serve/app.js");
const STYLE: &str = include_str!("../serve/app.css");

/// What `shapeit serve` was asked for.
#[derive(Clone, Debug, Default)]
pub struct ServeOptions {
    /// 0 lets the system choose.
    pub port: u16,
    pub file: Option<PathBuf>,
    pub software_render: bool,
}

/// A running server, for whoever started it.
pub struct Serving {
    /// The address to open, secret included.
    pub url: String,
    pub port: u16,
    pub secret: String,
}

/// Draws the window for browsers until `stop` is set or the window is
/// closed from its menu. `ready` gets the address once it listens.
pub fn serve(
    startup: Startup,
    options: ServeOptions,
    stop: Arc<AtomicBool>,
    ready: impl FnOnce(&Serving),
) -> Result<(), String> {
    let render = render_state(options.software_render || startup.settings.software_render)?;
    let listener = TcpListener::bind(("127.0.0.1", options.port)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let secret = shapeit_mcp::live::new_secret().map_err(|e| e.to_string())?;
    let (sender, receiver) = mpsc::channel();
    let guard = Guard {
        port,
        secret: secret.clone(),
    };
    {
        let sender = sender.clone();
        std::thread::Builder::new()
            .name("serve-accept".into())
            .spawn(move || accept(listener, guard, sender))
            .map_err(|e| e.to_string())?;
    }

    let tr = shapeit_i18n::Localizer::new(language_of(&startup.settings));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    {
        let sender = sender.clone();
        ctx.set_request_repaint_callback(move |info| {
            let _ = sender.send(Input::Wake(info.delay));
        });
    }
    let mut app = ShapeItApp::new(tr, startup);
    app.headless = true;
    // Tests never touch the keyring of the machine.
    #[cfg(test)]
    {
        app.secrets = Arc::new(shapeit_secrets::MemoryStore::default());
    }
    app.render = Some(render.clone());
    app.read_system_look();
    app.apply_theme(&ctx);
    app.start_bridge(&ctx);
    if let Some(file) = &options.file {
        app.open_file(file);
    }
    ready(&Serving {
        url: format!("http://127.0.0.1:{port}/?s={secret}"),
        port,
        secret,
    });
    let mut screen = Screen::new(render);
    screen.run(&ctx, &mut app, &receiver, &stop);
    Ok(())
}

// ---------------------------------------------------------------- graphics

fn render_state(software: bool) -> Result<egui_wgpu::RenderState, String> {
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    if std::env::var_os("WGPU_BACKEND").is_none() {
        setup.instance_descriptor.backends = shapeit_render::backends();
    }
    if software {
        setup.native_adapter_selector = Some(Arc::new(crate::software_adapter));
    }
    let setup = egui_wgpu::WgpuSetup::CreateNew(setup);
    let instance = pollster::block_on(setup.new_instance());
    pollster::block_on(egui_wgpu::RenderState::create(
        &egui_wgpu::WgpuConfiguration {
            wgpu_setup: setup,
            ..Default::default()
        },
        &instance,
        None,
        egui_wgpu::RendererOptions::default(),
    ))
    .map_err(|e| e.to_string())
}

/// The size the browser shows the window at.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Size {
    width: f32,
    height: f32,
    pixels_per_point: f32,
}

impl Default for Size {
    fn default() -> Self {
        Self {
            width: 1280.0,
            height: 800.0,
            pixels_per_point: 1.0,
        }
    }
}

impl Size {
    fn pixels(&self) -> [u32; 2] {
        [
            ((self.width * self.pixels_per_point).round() as u32).clamp(1, 8192),
            ((self.height * self.pixels_per_point).round() as u32).clamp(1, 8192),
        ]
    }
}

/// Draws egui's output into memory.
fn paint(
    render: &egui_wgpu::RenderState,
    ctx: &egui::Context,
    output: &egui::FullOutput,
    size: Size,
) -> Result<Vec<u8>, String> {
    let mut renderer = render.renderer.write();
    for (id, delta) in &output.textures_delta.set {
        for delta in delta {
            renderer.update_texture(&render.device, &render.queue, *id, delta);
        }
    }
    let [width, height] = size.pixels();
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point: size.pixels_per_point,
    };
    let shapes = ctx.tessellate(output.shapes.clone(), size.pixels_per_point);
    let mut encoder = render
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("serve"),
        });
    let user = renderer.update_buffers(
        &render.device,
        &render.queue,
        &mut encoder,
        &shapes,
        &screen,
    );
    let texture = render.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("serve frame"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: render.target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let fill = ctx
        .global_style()
        .visuals
        .panel_fill
        .to_normalized_gamma_f32();
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("serve"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(fill[0]),
                            g: f64::from(fill[1]),
                            b: f64::from(fill[2]),
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            })
            .forget_lifetime();
        renderer.render(&mut pass, &shapes, &screen);
    }
    // Copy the picture out, rows padded as the card wants them.
    let row = width as usize * 4;
    let padded = row.div_ceil(256) * 256;
    let buffer = render.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("serve readback"),
        size: (padded * height as usize) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded as u32),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let index = render
        .queue
        .submit(user.into_iter().chain(std::iter::once(encoder.finish())));
    for id in &output.textures_delta.free {
        renderer.free_texture(id);
    }
    drop(renderer);
    let slice = buffer.slice(..);
    let (done, mapped) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = done.send(r);
    });
    render
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: Some(Duration::from_secs(10)),
        })
        .map_err(|e| e.to_string())?;
    mapped
        .recv()
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
    let mut pixels = Vec::with_capacity(row * height as usize);
    for line in data.chunks(padded) {
        pixels.extend_from_slice(&line[..row]);
    }
    if render.target_format == wgpu::TextureFormat::Bgra8Unorm {
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
    }
    Ok(pixels)
}

fn png(pixels: &[u8], [width, height]: [u32; 2]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(pixels).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

// ------------------------------------------------------------------- frames

/// What reaches the drawing loop.
enum Input {
    Joined(u64, Sender<Output>),
    Left(u64),
    Message(String),
    /// egui wants a frame after this delay.
    Wake(Duration),
}

/// What goes to a browser.
#[derive(Clone)]
enum Output {
    Frame(Arc<Vec<u8>>),
    Text(Arc<String>),
}

/// A message from the browser.
#[derive(Deserialize, Debug, PartialEq)]
#[serde(tag = "t", rename_all = "lowercase")]
enum ClientMessage {
    Size {
        w: f32,
        h: f32,
        dpr: f32,
    },
    Move {
        x: f32,
        y: f32,
    },
    Button {
        x: f32,
        y: f32,
        b: u8,
        down: bool,
        #[serde(default)]
        m: Mods,
    },
    Wheel {
        dx: f32,
        dy: f32,
        #[serde(default)]
        m: Mods,
    },
    Key {
        key: String,
        code: String,
        down: bool,
        #[serde(default)]
        repeat: bool,
        #[serde(default)]
        m: Mods,
    },
    Text {
        s: String,
    },
    Paste {
        s: String,
    },
    /// A mirror text field got a new value.
    Set {
        id: String,
        s: String,
    },
    Leave,
    Blur,
}

#[derive(Deserialize, Debug, Default, PartialEq, Clone, Copy)]
struct Mods {
    #[serde(default)]
    a: bool,
    #[serde(default)]
    c: bool,
    #[serde(default)]
    s: bool,
    #[serde(default)]
    m: bool,
}

impl Mods {
    fn egui(self) -> egui::Modifiers {
        egui::Modifiers {
            alt: self.a,
            ctrl: self.c,
            shift: self.s,
            mac_cmd: self.m,
            command: self.c || self.m,
        }
    }
}

struct Screen {
    render: egui_wgpu::RenderState,
    size: Size,
    clients: Vec<(u64, Sender<Output>)>,
    /// Events for the coming frames, one batch a frame.
    pending: VecDeque<Vec<egui::Event>>,
    modifiers: egui::Modifiers,
    started: Instant,
    /// When egui asked for the next frame.
    due: Option<Instant>,
    last_frame: Option<Arc<Vec<u8>>>,
    last_pixels: Vec<u8>,
    last_tree: Option<Arc<String>>,
    /// The bounds of the mirror's nodes, for text set through the mirror.
    bounds: std::collections::HashMap<String, egui::Rect>,
    title: String,
}

impl Screen {
    fn new(render: egui_wgpu::RenderState) -> Self {
        Self {
            render,
            size: Size::default(),
            clients: Vec::new(),
            pending: VecDeque::new(),
            modifiers: egui::Modifiers::NONE,
            started: Instant::now(),
            due: Some(Instant::now()),
            last_frame: None,
            last_pixels: Vec::new(),
            last_tree: None,
            bounds: std::collections::HashMap::new(),
            title: String::new(),
        }
    }

    fn run(
        &mut self,
        ctx: &egui::Context,
        app: &mut ShapeItApp,
        receiver: &Receiver<Input>,
        stop: &AtomicBool,
    ) {
        while !stop.load(Ordering::Relaxed) {
            let wait = match (self.pending.is_empty(), self.due) {
                (false, _) => Duration::ZERO,
                (true, Some(due)) => due.saturating_duration_since(Instant::now()),
                (true, None) => Duration::from_millis(250),
            }
            .min(Duration::from_millis(250));
            match receiver.recv_timeout(wait) {
                Ok(input) => {
                    self.take(input);
                    while let Ok(input) = receiver.try_recv() {
                        self.take(input);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let due = self.due.is_some_and(|d| d <= Instant::now());
            if self.pending.is_empty() && !due {
                continue;
            }
            if self.clients.is_empty() && self.pending.is_empty() {
                // Nobody watches: the document still rebuilds, frames wait.
                self.due = None;
                continue;
            }
            if !self.frame(ctx, app) {
                return;
            }
        }
    }

    fn take(&mut self, input: Input) {
        match input {
            Input::Joined(id, sender) => {
                if let Some(frame) = &self.last_frame {
                    let _ = sender.send(Output::Frame(frame.clone()));
                }
                if let Some(tree) = &self.last_tree {
                    let _ = sender.send(Output::Text(tree.clone()));
                }
                self.clients.push((id, sender));
                self.due = Some(Instant::now());
            }
            Input::Left(id) => self.clients.retain(|(c, _)| *c != id),
            Input::Wake(delay) => {
                let at = Instant::now() + delay.min(Duration::from_secs(3600));
                self.due = Some(self.due.map_or(at, |d| d.min(at)));
            }
            Input::Message(text) => {
                // A message that is not ours is ignored.
                if let Ok(message) = serde_json::from_str::<ClientMessage>(&text) {
                    self.message(message);
                }
            }
        }
    }

    fn message(&mut self, message: ClientMessage) {
        let mut events = Vec::new();
        match message {
            ClientMessage::Size { w, h, dpr } => {
                let size = Size {
                    width: w.clamp(64.0, 4096.0),
                    height: h.clamp(64.0, 4096.0),
                    pixels_per_point: dpr.clamp(0.5, 4.0),
                };
                if size != self.size {
                    self.size = size;
                    self.last_pixels.clear();
                }
                self.due = Some(Instant::now());
            }
            ClientMessage::Move { x, y } => {
                events.push(egui::Event::PointerMoved(egui::pos2(x, y)))
            }
            ClientMessage::Button { x, y, b, down, m } => {
                self.set_modifiers(m.egui(), &mut events);
                let button = match b {
                    1 => egui::PointerButton::Middle,
                    2 => egui::PointerButton::Secondary,
                    3 => egui::PointerButton::Extra1,
                    4 => egui::PointerButton::Extra2,
                    _ => egui::PointerButton::Primary,
                };
                let pos = egui::pos2(x, y);
                events.push(egui::Event::PointerMoved(pos));
                events.push(egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: down,
                    modifiers: self.modifiers,
                });
            }
            ClientMessage::Wheel { dx, dy, m } => {
                self.set_modifiers(m.egui(), &mut events);
                events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(dx, dy),
                    modifiers: self.modifiers,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                });
            }
            ClientMessage::Key {
                key,
                code,
                down,
                repeat,
                m,
            } => {
                self.set_modifiers(m.egui(), &mut events);
                let physical = egui::Key::from_name(&code);
                let logical = logical_key(&key).or(physical);
                if let Some(logical) = logical {
                    if down && self.modifiers.command && !self.modifiers.shift {
                        match physical.unwrap_or(logical) {
                            egui::Key::C => events.push(egui::Event::Copy),
                            egui::Key::X => events.push(egui::Event::Cut),
                            _ => {}
                        }
                    }
                    events.push(egui::Event::Key {
                        key: logical,
                        physical_key: physical,
                        pressed: down,
                        repeat,
                        modifiers: self.modifiers,
                    });
                }
            }
            ClientMessage::Text { s } => {
                if !s.chars().any(char::is_control) {
                    events.push(egui::Event::Text(s));
                }
            }
            ClientMessage::Paste { s } => events.push(egui::Event::Paste(s)),
            ClientMessage::Set { id, s } => {
                // Click into the field, select all, then type the value:
                // what a person would do, one frame a step.
                if let Some(rect) = self.bounds.get(&id).copied() {
                    let pos = rect.center();
                    for pressed in [true, false] {
                        self.pending.push_back(vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ]);
                    }
                    let all = egui::Modifiers::COMMAND;
                    self.pending.push_back(vec![egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: Some(egui::Key::A),
                        pressed: true,
                        repeat: false,
                        modifiers: all,
                    }]);
                    let mut typing = vec![egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: Some(egui::Key::A),
                        pressed: false,
                        repeat: false,
                        modifiers: all,
                    }];
                    if s.is_empty() {
                        typing.push(egui::Event::Key {
                            key: egui::Key::Delete,
                            physical_key: Some(egui::Key::Delete),
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        });
                    } else {
                        typing.push(egui::Event::Text(s));
                    }
                    self.pending.push_back(typing);
                }
            }
            ClientMessage::Leave => events.push(egui::Event::PointerGone),
            ClientMessage::Blur => {
                self.modifiers = egui::Modifiers::NONE;
                events.push(egui::Event::WindowFocused(false));
            }
        }
        if !events.is_empty() {
            self.pending.push_back(events);
        }
    }

    fn set_modifiers(&mut self, modifiers: egui::Modifiers, events: &mut Vec<egui::Event>) {
        if modifiers != self.modifiers {
            self.modifiers = modifiers;
            events.push(egui::Event::ModifiersChanged(modifiers));
        }
    }

    /// Runs and paints one frame; `false` once the window closes itself.
    fn frame(&mut self, ctx: &egui::Context, app: &mut ShapeItApp) -> bool {
        let events = self.pending.pop_front().unwrap_or_default();
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(self.size.width, self.size.height),
            )),
            time: Some(self.started.elapsed().as_secs_f64()),
            events,
            focused: true,
            max_texture_side: Some(self.render.device.limits().max_texture_dimension_2d as usize),
            ..Default::default()
        };
        if let Some(viewport) = raw.viewports.get_mut(&egui::ViewportId::ROOT) {
            viewport.native_pixels_per_point = Some(self.size.pixels_per_point);
            viewport.focused = Some(true);
        }
        self.due = None;
        let mut output = ctx.run_ui(raw, |ui| app.draw(ui));
        let mut closing = false;
        if let Some(viewport) = output.viewport_output.get(&egui::ViewportId::ROOT) {
            if viewport.repaint_delay < Duration::from_secs(3600) {
                let at = Instant::now() + viewport.repaint_delay;
                self.due = Some(self.due.map_or(at, |d| d.min(at)));
            }
            for command in &viewport.commands {
                match command {
                    egui::ViewportCommand::Title(title) if *title != self.title => {
                        self.title = title.clone();
                        self.broadcast_json(&serde_json::json!({"t": "title", "s": title}));
                    }
                    egui::ViewportCommand::Close => closing = true,
                    _ => {}
                }
            }
        }
        self.platform(&output.platform_output);
        let painted = paint(&self.render, ctx, &output, self.size);
        // Applied by `paint`, or lost with a failed frame: egui must hear so.
        output.textures_delta.clear();
        match painted {
            Ok(pixels) if pixels != self.last_pixels => {
                if let Ok(frame) = png(&pixels, self.size.pixels()) {
                    let frame = Arc::new(frame);
                    self.broadcast(&Output::Frame(frame.clone()));
                    self.last_frame = Some(frame);
                }
                self.last_pixels = pixels;
            }
            Ok(_) => {}
            Err(e) => eprintln!("serve: {e}"),
        }
        if let Some(update) = &output.platform_output.accesskit_update {
            let (nodes, bounds) = mirror(update);
            self.bounds = bounds;
            let tree = serde_json::json!({"t": "tree", "nodes": nodes}).to_string();
            if self.last_tree.as_deref() != Some(&tree) {
                let tree = Arc::new(tree);
                self.broadcast(&Output::Text(tree.clone()));
                self.last_tree = Some(tree);
            }
        }
        !closing
    }

    fn platform(&mut self, output: &egui::PlatformOutput) {
        let cursor = css_cursor(output.cursor_icon);
        self.broadcast_json(&serde_json::json!({"t": "cursor", "c": cursor}));
        for command in &output.commands {
            match command {
                egui::OutputCommand::CopyText(text) => {
                    self.broadcast_json(&serde_json::json!({"t": "copy", "s": text}));
                }
                egui::OutputCommand::OpenUrl(open) => {
                    self.broadcast_json(&serde_json::json!({"t": "open", "url": open.url}));
                }
                _ => {}
            }
        }
    }

    fn broadcast_json(&mut self, value: &serde_json::Value) {
        self.broadcast(&Output::Text(Arc::new(value.to_string())));
    }

    fn broadcast(&mut self, output: &Output) {
        self.clients
            .retain(|(_, sender)| sender.send(output.clone()).is_ok());
    }
}

/// The key a browser's `KeyboardEvent.key` names.
fn logical_key(key: &str) -> Option<egui::Key> {
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => egui::Key::from_name(&c.to_uppercase().to_string()).or(match c {
            ' ' => Some(egui::Key::Space),
            _ => None,
        }),
        _ => egui::Key::from_name(key),
    }
}

fn css_cursor(icon: egui::CursorIcon) -> &'static str {
    use egui::CursorIcon as C;
    match icon {
        C::PointingHand => "pointer",
        C::Text | C::VerticalText => "text",
        C::Crosshair => "crosshair",
        C::Grab => "grab",
        C::Grabbing => "grabbing",
        C::Move | C::AllScroll => "move",
        C::NotAllowed | C::NoDrop => "not-allowed",
        C::Wait => "wait",
        C::Progress => "progress",
        C::Help => "help",
        C::ResizeHorizontal | C::ResizeColumn | C::ResizeEast | C::ResizeWest => "ew-resize",
        C::ResizeVertical | C::ResizeRow | C::ResizeNorth | C::ResizeSouth => "ns-resize",
        C::ResizeNeSw | C::ResizeNorthEast | C::ResizeSouthWest => "nesw-resize",
        C::ResizeNwSe | C::ResizeNorthWest | C::ResizeSouthEast => "nwse-resize",
        C::None => "none",
        _ => "default",
    }
}

// ------------------------------------------------------------------- mirror

/// The ARIA role of an AccessKit role, `None` for nodes the mirror leaves
/// out unless they carry a name.
fn aria_role(role: accesskit::Role) -> Option<&'static str> {
    use accesskit::Role as R;
    Some(match role {
        R::Button | R::DefaultButton => "button",
        R::CheckBox => "checkbox",
        R::RadioButton => "radio",
        R::Switch => "switch",
        R::TextInput | R::SearchInput | R::EmailInput | R::NumberInput | R::PasswordInput => {
            "textbox"
        }
        R::MultilineTextInput => "textarea",
        R::Link => "link",
        R::Label => "text",
        R::Heading => "heading",
        R::Image => "img",
        R::Slider => "slider",
        R::SpinButton => "spinbutton",
        R::ComboBox => "combobox",
        R::MenuBar => "menubar",
        R::Menu => "menu",
        R::MenuItem => "menuitem",
        R::MenuItemCheckBox => "menuitemcheckbox",
        R::MenuItemRadio => "menuitemradio",
        R::Tab => "tab",
        R::TabList => "tablist",
        R::ProgressIndicator => "progressbar",
        R::Window | R::Dialog => "dialog",
        R::AlertDialog => "alertdialog",
        R::ListItem => "listitem",
        R::Tooltip => "tooltip",
        _ => return None,
    })
}

/// The nodes of the mirror and where each one is, from a full tree.
fn mirror(
    update: &accesskit::TreeUpdate,
) -> (
    Vec<serde_json::Value>,
    std::collections::HashMap<String, egui::Rect>,
) {
    let labels: std::collections::HashMap<accesskit::NodeId, &str> = update
        .nodes
        .iter()
        .filter_map(|(id, node)| {
            node.label()
                .or_else(|| {
                    (node.role() == accesskit::Role::Label)
                        .then(|| node.value())
                        .flatten()
                })
                .map(|l| (*id, l))
        })
        .collect();
    let mut nodes = Vec::new();
    let mut bounds = std::collections::HashMap::new();
    for (id, node) in &update.nodes {
        let Some(rect) = node.bounds() else {
            continue;
        };
        let mut name = node.label().map(str::to_owned).unwrap_or_default();
        // egui puts the text of a label in its value.
        if name.is_empty() && node.role() == accesskit::Role::Label {
            name = node.value().map(str::to_owned).unwrap_or_default();
        }
        if name.is_empty() {
            name = node
                .labelled_by()
                .iter()
                .filter_map(|l| labels.get(l).copied())
                .collect::<Vec<_>>()
                .join(" ");
        }
        let role = match aria_role(node.role()) {
            Some(role) => role,
            None if !name.is_empty() && node.role() != accesskit::Role::Unknown => "group",
            None => continue,
        };
        if role == "text" && name.is_empty() {
            continue;
        }
        let key = id.0.to_string();
        let rect = egui::Rect::from_min_max(
            egui::pos2(rect.x0 as f32, rect.y0 as f32),
            egui::pos2(rect.x1 as f32, rect.y1 as f32),
        );
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            continue;
        }
        let mut entry = serde_json::json!({
            "id": key,
            "role": role,
            "name": name,
            "x": rect.min.x,
            "y": rect.min.y,
            "w": rect.width(),
            "h": rect.height(),
        });
        if node.is_disabled() {
            entry["disabled"] = true.into();
        }
        if let Some(toggled) = node.toggled() {
            entry["checked"] = (toggled == accesskit::Toggled::True).into();
        }
        if let Some(value) = node.value().filter(|_| role != "text") {
            entry["value"] = value.into();
        }
        bounds.insert(key, rect);
        nodes.push(entry);
    }
    (nodes, bounds)
}

// ------------------------------------------------------------------ network

/// What a request must carry to be let in.
#[derive(Clone)]
struct Guard {
    port: u16,
    secret: String,
}

impl Guard {
    /// The `Host` names this server answers to: its own, nothing else.
    fn host_ok(&self, host: Option<&str>) -> bool {
        host.is_some_and(|h| {
            h == format!("127.0.0.1:{}", self.port) || h == format!("localhost:{}", self.port)
        })
    }

    /// A browser sends `Origin`; it must be this server's own page.
    fn origin_ok(&self, origin: Option<&str>) -> bool {
        origin.is_none_or(|o| {
            o == format!("http://127.0.0.1:{}", self.port)
                || o == format!("http://localhost:{}", self.port)
        })
    }

    fn secret_ok(&self, query: Option<&str>) -> bool {
        let given = query
            .unwrap_or_default()
            .split('&')
            .find_map(|pair| pair.strip_prefix("s="))
            .unwrap_or_default();
        shapeit_mcp::live::same_secret(given.as_bytes(), self.secret.as_bytes())
    }
}

fn accept(listener: TcpListener, guard: Guard, sender: Sender<Input>) {
    for (id, stream) in (1u64..).zip(listener.incoming().flatten()) {
        let guard = guard.clone();
        let sender = sender.clone();
        let _ = std::thread::Builder::new()
            .name("serve-client".into())
            .spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = handle(stream, id, &guard, &sender);
            });
    }
}

/// The head of an HTTP request, read without taking it off the stream.
fn peek_head(stream: &TcpStream) -> Option<String> {
    let mut buffer = [0u8; 8192];
    let started = Instant::now();
    loop {
        let n = stream.peek(&mut buffer).ok()?;
        if n == 0 {
            return None;
        }
        let head = &buffer[..n];
        if let Some(end) = head.windows(4).position(|w| w == b"\r\n\r\n") {
            return Some(String::from_utf8_lossy(&head[..end]).into_owned());
        }
        if n == buffer.len() || started.elapsed() > Duration::from_secs(10) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

fn handle(
    mut stream: TcpStream,
    id: u64,
    guard: &Guard,
    sender: &Sender<Input>,
) -> std::io::Result<()> {
    let Some(head) = peek_head(&stream) else {
        return Ok(());
    };
    let websocket = header(&head, "upgrade").is_some_and(|u| u.eq_ignore_ascii_case("websocket"));
    if websocket {
        let guard = guard.clone();
        let check =
            move |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
                let host = request.headers().get("host").and_then(|h| h.to_str().ok());
                let origin = request
                    .headers()
                    .get("origin")
                    .and_then(|h| h.to_str().ok());
                let ok = request.uri().path() == "/ws"
                    && guard.host_ok(host)
                    && guard.origin_ok(origin)
                    && guard.secret_ok(request.uri().query());
                if ok {
                    Ok(response)
                } else {
                    let mut refused = ErrorResponse::new(Some("Forbidden".to_owned()));
                    *refused.status_mut() = tungstenite::http::StatusCode::FORBIDDEN;
                    Err(refused)
                }
            };
        let Ok(socket) = tungstenite::accept_hdr(stream, check) else {
            return Ok(());
        };
        talk(socket, id, sender);
        return Ok(());
    }
    // A plain request: read it off, answer, close.
    let mut buffer = vec![0u8; head.len() + 4];
    stream.read_exact(&mut buffer)?;
    let target = head
        .lines()
        .next()
        .and_then(|line| {
            let mut parts = line.split_whitespace();
            (parts.next() == Some("GET"))
                .then(|| parts.next())
                .flatten()
        })
        .unwrap_or_default();
    let (path, query) = target
        .split_once('?')
        .map_or((target, None), |(p, q)| (p, Some(q)));
    let allowed = guard.host_ok(header(&head, "host"));
    let (status, kind, body) = match (allowed, path) {
        (false, _) => ("403 Forbidden", "text/plain", "Forbidden"),
        (true, "/") if guard.secret_ok(query) => ("200 OK", "text/html; charset=utf-8", PAGE),
        (true, "/") => ("403 Forbidden", "text/plain", "Forbidden"),
        (true, "/app.js") => ("200 OK", "text/javascript; charset=utf-8", SCRIPT),
        (true, "/app.css") => ("200 OK", "text/css; charset=utf-8", STYLE),
        _ => ("404 Not Found", "text/plain", "Not found"),
    };
    let policy = format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src blob:; \
         connect-src ws://127.0.0.1:{port} ws://localhost:{port}; base-uri 'none'; \
         form-action 'none'; frame-ancestors 'none'",
        port = guard.port
    );
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Content-Security-Policy: {policy}\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

/// Passes frames to one browser and its input back, until either side goes.
fn talk(mut socket: WebSocket<TcpStream>, id: u64, sender: &Sender<Input>) {
    let (out, outgoing) = mpsc::channel();
    if sender.send(Input::Joined(id, out)).is_err() {
        return;
    }
    let _ = socket
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(10)));
    'talk: loop {
        while let Ok(output) = outgoing.try_recv() {
            let message = match output {
                Output::Frame(frame) => Message::Binary(frame.as_ref().clone().into()),
                Output::Text(text) => Message::Text(text.as_str().into()),
            };
            if socket.send(message).is_err() {
                break 'talk;
            }
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                if sender.send(Input::Message(text.to_string())).is_err() {
                    break;
                }
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => break,
        }
    }
    let _ = sender.send(Input::Left(id));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn browser_keys_become_egui_keys() {
        assert_eq!(logical_key("a"), Some(egui::Key::A));
        assert_eq!(logical_key("Enter"), Some(egui::Key::Enter));
        assert_eq!(logical_key(" "), Some(egui::Key::Space));
        assert_eq!(logical_key(","), Some(egui::Key::Comma));
        assert_eq!(egui::Key::from_name("KeyS"), Some(egui::Key::S));
        assert_eq!(egui::Key::from_name("Comma"), Some(egui::Key::Comma));
        assert_eq!(egui::Key::from_name("Digit1"), Some(egui::Key::Num1));
    }

    #[test]
    fn messages_are_read_and_unknown_ones_refused() {
        let m: ClientMessage =
            serde_json::from_str(r#"{"t":"button","x":1,"y":2,"b":0,"down":true}"#).unwrap();
        assert_eq!(
            m,
            ClientMessage::Button {
                x: 1.0,
                y: 2.0,
                b: 0,
                down: true,
                m: Mods::default()
            }
        );
        assert!(serde_json::from_str::<ClientMessage>(r#"{"t":"rm","path":"/"}"#).is_err());
    }

    #[test]
    fn only_this_server_with_its_secret_gets_in() {
        let guard = Guard {
            port: 4000,
            secret: "abc".into(),
        };
        assert!(guard.host_ok(Some("127.0.0.1:4000")));
        assert!(guard.host_ok(Some("localhost:4000")));
        assert!(!guard.host_ok(Some("evil.example:4000")));
        assert!(!guard.host_ok(None));
        assert!(guard.origin_ok(None));
        assert!(guard.origin_ok(Some("http://localhost:4000")));
        assert!(!guard.origin_ok(Some("http://evil.example")));
        assert!(guard.secret_ok(Some("x=1&s=abc")));
        assert!(!guard.secret_ok(Some("s=abd")));
        assert!(!guard.secret_ok(None));
    }
}
