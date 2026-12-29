//! Drawing of the viewport: camera, grid and axes, rendered with wgpu into
//! a texture the window shows, or into an image without a window.

pub mod camera;
pub mod env;
pub mod viewport;

pub use egui_wgpu::wgpu;
pub use glam;

/// The graphics APIs ShapeIt uses on this system: the native one of each
/// platform. On Windows only DX12: its software rasteriser (WARP) is the
/// fallback without a graphics card, and the OpenGL and Vulkan drivers of
/// such machines have crashed the process (Windows ARM64 runners).
pub fn backends() -> wgpu::Backends {
    if cfg!(windows) {
        wgpu::Backends::DX12
    } else if cfg!(target_vendor = "apple") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN | wgpu::Backends::GL
    }
}
