//! Where the system has no reader of its own, a PDF is opened in another app.

use super::{Area, Refused, Selection, Target, UNREADABLE};

/// None ever exists.
pub enum Document {}

impl Document {
    pub fn open(_bytes: &[u8], _password: Option<&str>) -> Result<Document, Refused> {
        Err(UNREADABLE)
    }

    pub fn pages(&self) -> usize {
        match *self {}
    }

    pub fn size(&self, _page: usize) -> Option<(f32, f32)> {
        match *self {}
    }

    pub fn draw(&self, _page: usize, _size: (u32, u32)) -> Option<Vec<u8>> {
        match *self {}
    }

    pub fn links(&self, _page: usize, _most: usize) -> Vec<(Area, Target)> {
        match *self {}
    }

    pub fn text(&self, _page: usize) -> String {
        match *self {}
    }

    pub fn areas(&self, _page: usize, _start: usize, _length: usize) -> Vec<Area> {
        match *self {}
    }

    pub fn select(&self, _from: (usize, f32, f32), _to: (usize, f32, f32)) -> Selection {
        match *self {}
    }
}
