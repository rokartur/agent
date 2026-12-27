//! A lone Alt tap opens the application menu off macOS (`desktop-alt-tap.ts`). The window has no menu bar there, so Alt
//! has nothing to reveal: the tap pops the menu up instead. Any other key held with Alt, before or during, is a chord and
//! opens nothing.

use std::collections::HashSet;

use gpui_kit::Modifiers;

/// The title bar heights: the menu opens under the title bar, at the window's left edge.
pub const MENU_TOP: f32 = if cfg!(windows) { 40. } else { 52. };

#[derive(Default)]
pub struct AltTap {
    held: HashSet<String>,
    armed: bool,
    was: Modifiers,
}

impl AltTap {
    /// The modifiers changed; true when a lone Alt was let go.
    pub fn modifiers(&mut self, now: Modifiers) -> bool {
        let was = std::mem::replace(&mut self.was, now);
        let alone = now == Modifiers::alt();
        let tapped = self.armed && was.alt && now == Modifiers::none();
        // Alt with a modifier let go of first is the end of a chord, no tap.
        self.armed = alone && !was.modified() && self.held.is_empty();
        tapped
    }

    pub fn key_down(&mut self, key: &str) {
        self.held.insert(key.into());
        self.armed = false;
    }

    pub fn key_up(&mut self, key: &str) {
        self.held.remove(key);
    }

    /// A click or a wheel turn with Alt down is a gesture of its own.
    pub fn disarm(&mut self) {
        self.armed = false;
    }

    /// Key releases that happen while unfocused never arrive.
    pub fn reset(&mut self) {
        *self = AltTap::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_alt_opens_the_menu_on_release_each_time() {
        let mut tap = AltTap::default();
        for _ in 0..2 {
            assert!(!tap.modifiers(Modifiers::alt()));
            assert!(tap.modifiers(Modifiers::none()));
        }
    }

    #[test]
    fn alt_with_anything_else_is_a_chord() {
        let mut tap = AltTap::default();
        tap.modifiers(Modifiers::alt());
        tap.key_down("f");
        tap.key_up("f");
        assert!(!tap.modifiers(Modifiers::none()), "a key during the hold");

        tap.key_down("b");
        tap.modifiers(Modifiers::alt());
        assert!(!tap.modifiers(Modifiers::none()), "a key already down");
        tap.key_up("b");

        for other in [Modifiers::control(), Modifiers::shift(), Modifiers::command()] {
            tap.modifiers(other);
            tap.modifiers(other | Modifiers::alt());
            assert!(!tap.modifiers(Modifiers::none()));
            tap.modifiers(other | Modifiers::alt());
            tap.modifiers(Modifiers::alt());
            assert!(!tap.modifiers(Modifiers::none()));
        }

        tap.modifiers(Modifiers::alt());
        tap.disarm();
        assert!(!tap.modifiers(Modifiers::none()), "a click during the hold");
    }

    #[test]
    fn losing_the_focus_disarms_and_forgets_the_held_keys() {
        let mut tap = AltTap::default();
        tap.modifiers(Modifiers::alt());
        tap.key_down("tab");
        tap.reset();
        assert!(!tap.modifiers(Modifiers::none()));
        tap.modifiers(Modifiers::alt());
        assert!(tap.modifiers(Modifiers::none()));
    }
}
