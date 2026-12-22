//! Input names come from a fresh device list, never directly from the renderer.
//! Persist names, not AVFoundation indices which change on hot plug.
use super::{Setup, find_tool};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn parse(lines: &str, mac: bool) -> Vec<(String, String)> {
    let mut audio = false;
    let mut inputs = Vec::<(String, String)>::new();
    for line in lines.lines() {
        let (name, id) = if mac {
            if line.contains("AVFoundation audio devices:") {
                audio = true;
                continue;
            }
            if !audio {
                continue;
            }
            let Some((index, name)) = line.split_once("] [").and_then(|(_, part)| part.split_once("] ")) else {
                continue;
            };
            let Ok(i) = index.parse::<u32>() else {
                continue;
            };
            (name.trim(), format!(":{i}"))
        } else {
            let Some(name) = line.split_whitespace().nth(1) else {
                continue;
            };
            if name.ends_with(".monitor") {
                continue;
            }
            (name, name.to_owned())
        };
        if !name.is_empty() && name.len() <= 512 && !inputs.iter().any(|(n, _)| n == name) {
            inputs.push((name.into(), id));
        }
        if inputs.len() == 128 {
            break;
        }
    }
    inputs
}

pub(super) fn available(setup: &Setup) -> Result<Vec<(String, String)>, String> {
    if setup.fake.is_some() {
        return Ok(vec![("Studio microphone".into(), ":0".into()), ("USB microphone".into(), ":1".into())]);
    }
    let ffmpeg = setup.ffmpeg.as_ref().ok_or("Microphone selection needs ffmpeg.")?;
    let mac = cfg!(target_os = "macos");
    let mut cmd = if mac {
        let mut c = Command::new(ffmpeg);
        c.args(["-hide_banner", "-f", "avfoundation", "-list_devices", "true", "-i", ""]).stdout(Stdio::null()).stderr(Stdio::piped());
        c
    } else if cfg!(target_os = "linux") {
        let tool = find_tool("pactl", std::env::var_os("PATH").as_deref()).ok_or("Microphone selection needs pactl.")?;
        let mut c = Command::new(tool);
        c.args(["list", "short", "sources"]).stdout(Stdio::piped()).stderr(Stdio::null());
        c
    } else {
        return Err("Microphone selection is not available on this system.".into());
    };
    let mut child = cmd.stdin(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let stream: Box<dyn Read + Send> = if mac { Box::new(child.stderr.take().unwrap()) } else { Box::new(child.stdout.take().unwrap()) };
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if stream.take(256 * 1024).read_to_end(&mut bytes).is_ok() {
            let _ = send.send(bytes);
        }
    });
    let start = Instant::now();
    while !matches!(child.try_wait(), Ok(Some(_))) {
        if start.elapsed() > Duration::from_secs(3) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Microphone list timed out.".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let bytes = recv.recv_timeout(Duration::from_millis(500)).map_err(|_| "Cannot read the microphone list.")?;
    Ok(parse(&String::from_utf8_lossy(&bytes), mac))
}

pub(super) fn select(order: &[String], inputs: &[(String, String)]) -> Option<String> {
    order.iter().take(128).find_map(|name| inputs.iter().find(|(device, _)| device == name).map(|(_, id)| id.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio_indices_are_resolved_against_current_devices() {
        let mac = parse("[AVF @ addr] AVFoundation video devices:\n[AVF @ addr] [0] Camera\n[AVF @ addr] AVFoundation audio devices:\n[AVF @ addr] [0] Mic\n[AVF @ addr] [12] USB Microphone", true);
        assert_eq!(mac.len(), 2);
        assert_eq!(select(&["Camera".into(), "USB Microphone".into(), "Mic".into()], &mac).as_deref(), Some(":12"));
        assert_eq!(select(&["USB Microphone".into(), "Mic".into()], &mac[..1]).as_deref(), Some(":0"));
        assert_eq!(select(&[":3".into()], &mac), None);
        let linux = parse("21\talsa.monitor\tPulseAudio\n31\talsa.mic\tPulseAudio", false);
        assert_eq!(linux, [("alsa.mic".into(), "alsa.mic".into())]);
    }
}
