//! A module about documents.
use std::{collections::HashMap, sync::Arc};

/// Errors a reader sees.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem<'a> {
    Missing(&'a str),
    Late { by: u64, why: Option<String> },
}

const LIMIT: usize = 0xff_u8 as usize + 1_024;
static NAME: &str = r#"raw "text""#;

pub trait Read: Send + 'static {
    type Item;
    fn next(&mut self) -> Option<Self::Item>;
}

impl<'a, T: Into<String> + ?Sized> From<&'a T> for Problem<'a> where T: AsRef<str> {
    fn from(value: &'a T) -> Self {
        match value.as_ref() {
            "" => Problem::Missing("nothing\n\u{1F600}"),
            text if text.len() > LIMIT => Self::Late { by: 3.5e2 as u64, why: None },
            _ => unreachable!("{value:?} at {}", line!()),
        }
    }
}

/* A block /* nested */ comment */
async fn run(map: &HashMap<char, Arc<[u8]>>) -> Result<(), Box<dyn std::error::Error>> {
    let mut total = 0;
    'outer: for (key, bytes) in map.iter().filter(|(k, _)| **k != 'x') {
        while let Some(byte) = bytes.first() {
            total += i32::from(*byte) << 2;
            if total % 7 == 0 { break 'outer; }
        }
        println!("{key} = {total:>5}", total = total);
    }
    macro_rules! twice { ($x:expr) => { $x * 2 }; }
    let _ = b"bytes\x00"; let _closure = move || twice!(total);
    fetch("https://example.com").await?;
    Ok(())
}
