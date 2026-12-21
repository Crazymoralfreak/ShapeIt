//! Drawing of the viewport: camera, grid and axes, rendered with wgpu into
//! a texture the window shows, or into an image without a window.

pub mod camera;
pub mod viewport;

pub use egui_wgpu::wgpu;
pub use glam;
