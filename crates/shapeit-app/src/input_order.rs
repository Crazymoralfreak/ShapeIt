//! Typing that lands in the same frame as the click before it.
//!
//! A slow frame hands over a click and what was typed after it together.
//! The field the click goes to takes the keyboard, and its selection, only
//! once that frame is over, so the text was lost or added to the old value.
//! What follows a click therefore waits for the next frame.

use eframe::egui::{Event, PointerButton, RawInput};

/// Events still to be given to the window.
#[derive(Default)]
pub(crate) struct Held(Vec<Event>);

impl Held {
    /// Puts what was held back first, then holds back everything from the
    /// first typing that follows a click. Whether another frame is needed.
    pub(crate) fn order(&mut self, input: &mut RawInput) -> bool {
        if !self.0.is_empty() {
            let mut events = std::mem::take(&mut self.0);
            events.append(&mut input.events);
            input.events = events;
        }
        let mut clicked = false;
        let late = input.events.iter().position(|event| match event {
            Event::PointerButton {
                button: PointerButton::Primary,
                pressed: false,
                ..
            } => {
                clicked = true;
                false
            }
            Event::Text(_) | Event::Paste(_) | Event::Key { pressed: true, .. } => clicked,
            _ => false,
        });
        if let Some(at) = late {
            self.0 = input.events.split_off(at);
        }
        !self.0.is_empty()
    }
}
