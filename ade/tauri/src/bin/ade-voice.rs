//! `ade-voice`: the engine of the local voices on macOS (../speech/engine.rs says why it is a program of its own).
//! Elsewhere the app runs the engine itself, and this program is not packaged.

#[path = "../speech/engine.rs"]
#[allow(dead_code)]
mod engine;
#[path = "../speech/pcm.rs"]
#[allow(dead_code)]
mod pcm;

fn main() {
    engine::run();
}
