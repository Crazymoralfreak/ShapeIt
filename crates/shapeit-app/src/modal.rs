//! One look for the dialogs: in the middle of the window, never taller than
//! it, scrolling when there is more, and closed by Esc.

use eframe::egui;

fn shape<'a>(window: egui::Window<'a>, ctx: &egui::Context) -> egui::Window<'a> {
    let screen = ctx.content_rect();
    window
        .collapsible(false)
        .vscroll(true)
        .max_height((screen.height() - 110.0).max(160.0))
        .max_width((screen.width() - 40.0).max(240.0))
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(screen.center())
        .constrain_to(screen)
}

/// A dialog with a close button; Esc closes it too.
pub fn window<'a>(
    ctx: &egui::Context,
    title: impl Into<egui::WidgetText>,
    open: &'a mut bool,
) -> egui::Window<'a> {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
    }
    shape(egui::Window::new(title.into()), ctx).open(open)
}

/// A dialog that is answered by its own buttons.
pub fn question<'a>(ctx: &egui::Context, title: impl Into<egui::WidgetText>) -> egui::Window<'a> {
    shape(egui::Window::new(title.into()), ctx)
}
