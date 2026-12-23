//! Reads the terminal's input. crossterm does on Unix. On Windows it reads key records, from which the console has
//! already dropped the marks around a paste: a paste looks typed, and an empty one, which a terminal sends when the
//! clipboard holds only an image, leaves no trace. So where the terminal allows it, `windows` asks the console for the
//! raw input instead and `decoder` makes the events of it.

#[cfg(any(windows, test))]
mod decoder;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
pub(super) use crossterm::event::{poll, read};
#[cfg(windows)]
pub(super) use windows::{keep, poll, read, start, stop, without_key_records};
