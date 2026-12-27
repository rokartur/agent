//! The Device panel's logic apart from the window (`device-model.ts`): the stream's frames, where a pointer lands on a
//! screen, what a gesture or a key sends, how a host's devices are grouped, and which tools a device takes. T3 Code's
//! wording; license in web/public/licenses/t3-code-MIT.txt.

use std::time::Duration;

use ade_host::devices::frame::{HEADER, MAGIC};
use ade_host::devices::model::{DeviceInput, DeviceKey, DeviceSession, DeviceState, DeviceSummary, HostStatus, HostSummary, Orientation, Permission, Platform, TextSize, ToolVersion};
use gpui_kit::{Bounds, ImageFormat, Keystroke, Pixels, Point};

/// One image of a device's screen, as the host frames it.
#[derive(Debug, PartialEq)]
pub struct Frame {
    pub seq: u32,
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    pub image: Vec<u8>,
}

/// A frame: `ADF1`, its sequence number, width and height as little-endian u32, then a PNG or JPEG.
pub fn decode_frame(mut bytes: Vec<u8>) -> Option<Frame> {
    if bytes.len() < HEADER + 2 || !bytes.starts_with(MAGIC) {
        return None;
    }
    let number = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let (seq, width, height) = (number(4), number(8), number(12));
    let format = match bytes[HEADER..HEADER + 2] {
        [0x89, 0x50] => ImageFormat::Png,
        [0xff, 0xd8] => ImageFormat::Jpeg,
        _ => return None,
    };
    if width == 0 || height == 0 {
        return None;
    }
    bytes.drain(..HEADER);
    Some(Frame { seq, width, height, format, image: bytes })
}

/// A place on a screen, as fractions from its top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
}

/// Where a point of the window falls on a screen drawn in `bounds`, off it too; None while it has no size.
pub fn screen_spot(at: Point<Pixels>, bounds: Bounds<Pixels>) -> Option<Spot> {
    let (width, height) = (f64::from(bounds.size.width), f64::from(bounds.size.height));
    let (x, y) = (f64::from(at.x - bounds.origin.x), f64::from(at.y - bounds.origin.y));
    (width > 0. && height > 0.).then(|| Spot { x: x / width, y: y / height })
}

impl Spot {
    pub fn on_screen(self) -> bool {
        (0. ..=1.).contains(&self.x) && (0. ..=1.).contains(&self.y)
    }

    pub fn clamped(self) -> Spot {
        Spot { x: self.x.clamp(0., 1.), y: self.y.clamp(0., 1.) }
    }
}

/// A touch held this long is a long press.
const LONG_PRESS: u32 = 500;
/// A touch that moves less than this share of the screen is a tap.
const SLOP: f64 = 0.02;
const LONGEST: u32 = 10_000;

/// What a touch from `start` to `end` that lasted `held` sends: a tap, a long press or a swipe.
pub fn gesture(start: Spot, end: Spot, held: Duration) -> DeviceInput {
    let ms = u32::try_from((held.as_secs_f64() * 1000.).round() as u64).unwrap_or(LONGEST).min(LONGEST);
    let Spot { x, y } = start;
    if (end.x - x).hypot(end.y - y) > SLOP {
        return DeviceInput::Swipe { from_x: x, from_y: y, to_x: end.x, to_y: end.y, ms: ms.max(50) };
    }
    if ms >= LONG_PRESS { DeviceInput::Press { x, y, ms } } else { DeviceInput::Tap { x, y } }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    Text(String),
    Key(DeviceKey),
}

/// What a key pressed over a screen sends: a character as text, the others as keys. A shortcut, and Shift+Tab, which
/// leaves the screen, send nothing.
pub fn key_input(stroke: &Keystroke) -> Option<Typed> {
    let modifiers = stroke.modifiers;
    if modifiers.platform || modifiers.control || stroke.key == "tab" && modifiers.shift {
        return None;
    }
    let key = match stroke.key.as_str() {
        "enter" => DeviceKey::Enter,
        "backspace" => DeviceKey::Backspace,
        "delete" => DeviceKey::Delete,
        "tab" => DeviceKey::Tab,
        "escape" => DeviceKey::Escape,
        "up" => DeviceKey::Up,
        "down" => DeviceKey::Down,
        "left" => DeviceKey::Left,
        "right" => DeviceKey::Right,
        _ => return stroke.key_char.clone().filter(|text| text.chars().count() == 1).map(Typed::Text),
    };
    Some(Typed::Key(key))
}

/// The most characters the app types at a time.
pub const MAX_TEXT: usize = 2000;

/// Pasted text as the device types it: line breaks as `\n`, tabs kept, other control characters dropped, in pieces of
/// at most `MAX_TEXT` characters.
pub fn pasted_text(raw: &str) -> Vec<String> {
    let lines = raw.replace("\r\n", "\n").replace('\r', "\n");
    let kept: Vec<char> = lines.chars().filter(|letter| !letter.is_control() || matches!(letter, '\n' | '\t')).collect();
    kept.chunks(MAX_TEXT).map(|piece| piece.iter().collect()).collect()
}

/// A host's devices as T3 Code groups them, empty groups left out.
pub fn sections<'a>(devices: &[&'a DeviceSummary]) -> Vec<(&'static str, Vec<&'a DeviceSummary>)> {
    [("iOS Simulators", Platform::Ios, false), ("Android Emulators", Platform::Android, false), ("Android Devices", Platform::Android, true)]
        .into_iter()
        .map(|(title, platform, physical)| (title, devices.iter().copied().filter(|device| device.platform == platform && device.physical == physical).collect::<Vec<_>>()))
        .filter(|(_, devices)| !devices.is_empty())
        .collect()
}

/// `thread`'s open devices, the first opened first.
pub fn thread_sessions<'a>(state: &'a DeviceState, thread: &str) -> Vec<&'a DeviceSession> {
    let mut sessions: Vec<_> = state.sessions.iter().filter(|session| session.thread == thread).collect();
    sessions.sort_by_key(|session| session.opened_at);
    sessions
}

pub fn session_device<'a>(state: &'a DeviceState, session: &DeviceSession) -> Option<&'a DeviceSummary> {
    state.devices.iter().find(|device| device.host == session.host && device.id == session.device)
}

pub fn booting(state: &DeviceState, device: &DeviceSummary) -> bool {
    state.booting.iter().any(|entry| entry.device.host == device.host && entry.device.id == device.id)
}

/// What a host is doing, in a word or two.
pub fn host_status(host: &HostSummary) -> &'static str {
    match host.status {
        HostStatus::Disabled => "Off",
        HostStatus::Idle => "Not listed yet",
        HostStatus::Starting => "Finding devices…",
        HostStatus::Ready => "Ready",
        HostStatus::Failed => "Can't connect",
    }
}

/// T3 Code's warning for a list a tool answered with an error.
pub fn incomplete_note(host: &HostSummary) -> Option<String> {
    match host.incomplete.as_slice() {
        [] => None,
        [one] => Some(format!("{} list on {} may be incomplete.", one.name(), host.label)),
        [one, other, ..] => Some(format!("{} and {} lists on {} may be incomplete.", one.name(), other.name(), host.label)),
    }
}

pub fn screen_label(device: &DeviceSummary) -> &'static str {
    match (device.platform, device.physical) {
        (Platform::Ios, _) => "iOS Simulator screen",
        (Platform::Android, true) => "Android device screen",
        (Platform::Android, false) => "Android Emulator screen",
    }
}

pub const TEXT_SIZES: [(TextSize, &str); 4] = [(TextSize::Small, "Small"), (TextSize::Default, "Default"), (TextSize::Large, "Large"), (TextSize::ExtraLarge, "Extra large")];

pub const ORIENTATIONS: [(Orientation, &str); 4] =
    [(Orientation::Portrait, "Portrait"), (Orientation::LandscapeLeft, "Landscape left"), (Orientation::PortraitUpsideDown, "Upside down"), (Orientation::LandscapeRight, "Landscape right")];

/// The next orientation a quarter turn on; a device starts upright.
pub fn rotated(orientation: Option<Orientation>) -> Orientation {
    let at = ORIENTATIONS.iter().position(|(of, _)| Some(*of) == orientation).unwrap_or(0);
    ORIENTATIONS[(at + 1) % ORIENTATIONS.len()].0
}

/// Permissions as T3 Code offers them. iOS Simulators take notifications only from the app's own prompt.
pub fn permissions(platform: Platform) -> Vec<(Permission, &'static str)> {
    use Permission::*;
    let mut permissions = vec![(Camera, "Camera"), (Microphone, "Microphone"), (Photos, "Photos"), (Contacts, "Contacts"), (Calendar, "Calendar")];
    permissions.extend(match platform {
        Platform::Android => vec![(Location, "Location"), (Notifications, "Notifications"), (Motion, "Physical activity")],
        Platform::Ios => vec![(Reminders, "Reminders"), (Location, "Location"), (Motion, "Motion"), (MediaLibrary, "Media library"), (Faceid, "Face ID")],
    });
    permissions
}

pub const LOCATIONS: [(&str, f64, f64); 5] =
    [("San Francisco", 37.7749, -122.4194), ("New York", 40.7128, -74.006), ("London", 51.5074, -0.1278), ("Stockholm", 59.3293, 18.0686), ("Tokyo", 35.6762, 139.6503)];

/// Latitude and longitude typed into the Location fields, when both are numbers on the globe.
pub fn parse_location(latitude: &str, longitude: &str) -> Option<(f64, f64)> {
    let number = |typed: &str, most: f64| typed.trim().parse::<f64>().ok().filter(|value| value.is_finite() && value.abs() <= most);
    Some((number(latitude, 90.)?, number(longitude, 180.)?))
}

/// An app's bundle id or package name, as the device tools take it.
pub fn valid_app_id(id: &str) -> bool {
    let whole = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '_' | '-');
    id.len() <= 255 && id.starts_with(|first: char| first.is_ascii_alphanumeric()) && id.chars().all(whole) && !id.contains("..")
}

/// A link a device opens: a web address or an app's own scheme.
pub fn valid_url(url: &str) -> bool {
    let url = url.trim();
    let Some((scheme, rest)) = url.split_once(':') else { return false };
    let named = scheme.starts_with(|first: char| first.is_ascii_alphabetic()) && scheme.chars().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '+' | '.' | '-'));
    named && !rest.is_empty() && !url.contains(char::is_whitespace) && !["javascript", "file", "data"].contains(&scheme.to_ascii_lowercase().as_str())
}

/// A new SSH source as typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub label: String,
    pub target: String,
    pub port: String,
    pub identity: String,
}

impl Draft {
    /// What is wrong with it. The host checks it again.
    pub fn problem(&self) -> Option<&'static str> {
        let (label, target, port, identity) = (self.label.trim(), self.target.trim(), self.port.trim(), self.identity.trim());
        if label.is_empty() || label.encode_utf16().count() > 64 {
            return Some("Give the host a name of 1 to 64 characters.");
        }
        let shell = |letter: char| letter.is_whitespace() || "'\"`$;&|<>()\\*?!".contains(letter);
        if target.is_empty() || target.encode_utf16().count() > 255 || target.starts_with('-') || target.contains(shell) {
            return Some("Enter an SSH alias or user@host, without spaces or shell characters.");
        }
        if !port.is_empty() && port.parse::<u16>().ok().is_none_or(|port| port == 0) {
            return Some("The port is a number from 1 to 65535.");
        }
        if !identity.is_empty() && !identity.starts_with('/') && !identity.starts_with("~/") {
            return Some("The key file is a full path, or one that starts with ~/.");
        }
        None
    }
}

/// The versions of one host's tools by the tools' names, in the order "Check versions" shows them.
pub fn version_rows<'a>(versions: &'a [ToolVersion], host: &str) -> Vec<(&'a str, &'a ToolVersion)> {
    let named = |tool: &'a str| match tool {
        "xcode" => "Xcode",
        "emulator" => "Android Emulator",
        "axe" => "AXe",
        other => other,
    };
    versions.iter().filter(|version| version.host == host).map(|version| (named(&version.tool), version)).collect()
}

#[cfg(test)]
mod tests {
    use ade_host::devices::model::{HostKind, LOCAL};
    use gpui_kit::{point, px, size};

    use super::*;

    fn frame(magic: &str, image: &[u8], width: u32, height: u32) -> Vec<u8> {
        [magic.as_bytes(), &7u32.to_le_bytes(), &width.to_le_bytes(), &height.to_le_bytes(), image].concat()
    }

    fn device(id: &str, platform: Platform, physical: bool) -> DeviceSummary {
        DeviceSummary { host: LOCAL.into(), id: id.into(), platform, name: id.into(), version: String::new(), booted: true, physical }
    }

    #[test]
    fn a_frame_is_its_header_and_a_png_or_jpeg_and_anything_else_is_dropped() {
        let png = decode_frame(frame("ADF1", &[0x89, 0x50, 0x4e, 0x47], 6, 12)).unwrap();
        assert_eq!(png, Frame { seq: 7, width: 6, height: 12, format: ImageFormat::Png, image: vec![0x89, 0x50, 0x4e, 0x47] });
        assert_eq!(decode_frame(frame("ADF1", &[0xff, 0xd8, 0xff], 6, 12)).unwrap().format, ImageFormat::Jpeg);
        for other in [frame("XXXX", &[0x89, 0x50], 6, 12), frame("ADF1", &[0x47, 0x49, 0x46], 6, 12), frame("ADF1", &[0x89, 0x50], 0, 12), vec![0; 4]] {
            assert_eq!(decode_frame(other), None);
        }
    }

    #[test]
    fn a_point_is_a_fraction_of_the_drawn_screen() {
        let bounds = Bounds::new(point(px(100.), px(50.)), size(px(200.), px(400.)));
        let at = |x, y| screen_spot(point(px(x), px(y)), bounds).unwrap();
        assert_eq!(at(200., 250.), Spot { x: 0.5, y: 0.5 });
        assert!(at(200., 250.).on_screen() && !at(99., 250.).on_screen() && !at(200., 451.).on_screen());
        assert_eq!(at(0., 850.).clamped(), Spot { x: 0., y: 1. });
        assert_eq!(screen_spot(point(px(1.), px(1.)), Bounds::new(bounds.origin, size(px(0.), px(400.)))), None);
    }

    #[test]
    fn a_short_touch_taps_a_held_one_presses_and_a_moving_one_swipes() {
        let sent = |start: (f64, f64), end: (f64, f64), ms| gesture(Spot { x: start.0, y: start.1 }, Spot { x: end.0, y: end.1 }, Duration::from_millis(ms));
        assert_eq!(sent((0.5, 0.5), (0.505, 0.5), 120), DeviceInput::Tap { x: 0.5, y: 0.5 });
        assert_eq!(sent((0.5, 0.5), (0.5, 0.5), 900), DeviceInput::Press { x: 0.5, y: 0.5, ms: 900 });
        assert_eq!(sent((0.5, 0.8), (0.5, 0.2), 20), DeviceInput::Swipe { from_x: 0.5, from_y: 0.8, to_x: 0.5, to_y: 0.2, ms: 50 });
        assert_eq!(sent((0., 0.), (0., 0.), 60_000), DeviceInput::Press { x: 0., y: 0., ms: 10_000 });
    }

    #[test]
    fn characters_type_named_keys_press_and_shortcuts_and_shift_tab_stay_with_the_app() {
        let key = |stroke: &'static str, text: Option<&'static str>| key_input(&Keystroke { key_char: text.map(Into::into), ..Keystroke::parse(stroke).unwrap() });
        for (stroke, text) in [("a", "a"), ("alt-l", "ł"), ("space", " ")] {
            assert_eq!(key(stroke, Some(text)), Some(Typed::Text(text.into())));
        }
        assert_eq!(key("enter", Some("\n")), Some(Typed::Key(DeviceKey::Enter)));
        assert_eq!(key("left", None), Some(Typed::Key(DeviceKey::Left)));
        assert_eq!(key("tab", None), Some(Typed::Key(DeviceKey::Tab)));
        for (stroke, text) in [("shift-tab", None), ("cmd-s", Some("s")), ("ctrl-c", None), ("f5", None)] {
            assert_eq!(key(stroke, text), None, "{stroke}");
        }
    }

    #[test]
    fn pasted_text_keeps_its_lines_and_tabs_and_comes_in_pieces() {
        assert_eq!(pasted_text("hi there\r\nok\tdone\r"), ["hi there\nok\tdone\n"]);
        assert_eq!(pasted_text("a\u{0}b\u{1b}c\u{7f}d\u{85}e"), ["abcde"]);
        assert!(pasted_text("").is_empty() && pasted_text("\u{7}").is_empty());
        let long = pasted_text(&format!("{}xy", "ł".repeat(MAX_TEXT)));
        assert_eq!(long.iter().map(|piece| piece.chars().count()).collect::<Vec<_>>(), [MAX_TEXT, 2]);
        assert_eq!(long[1], "xy");
    }

    #[test]
    fn devices_are_grouped_as_t3_code_groups_them() {
        let (a, b, c) = (device("a", Platform::Android, true), device("b", Platform::Ios, false), device("c", Platform::Android, false));
        let grouped =
            |devices: &[&DeviceSummary]| sections(devices).into_iter().map(|(title, devices)| (title, devices.iter().map(|device| device.id.clone()).collect::<Vec<_>>())).collect::<Vec<_>>();
        assert_eq!(grouped(&[&a, &b, &c]), [("iOS Simulators", vec!["b".to_string()]), ("Android Emulators", vec!["c".into()]), ("Android Devices", vec!["a".into()])]);
        assert_eq!(grouped(&[&c]).len(), 1);
    }

    #[test]
    fn a_threads_devices_come_in_the_order_it_opened_them() {
        let session = |device: &str, thread: &str, opened_at| DeviceSession {
            thread: thread.into(),
            host: LOCAL.into(),
            device: device.into(),
            opened_as: None,
            platform: Platform::Ios,
            opened_at,
            by_agent: false,
        };
        let state = DeviceState {
            enabled: true,
            agent_access: false,
            onboarding_completed: true,
            hosts: vec![],
            devices: vec![],
            sessions: vec![session("b", "t1", 20), session("x", "t2", 5), session("a", "t1", 10)],
            booting: vec![],
            sources: vec![],
            listed_at: None,
            notice: None,
            revision: 0,
        };
        assert_eq!(thread_sessions(&state, "t1").iter().map(|session| session.device.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn a_hosts_state_and_incomplete_lists_read_as_t3_code_says_them() {
        let host =
            |incomplete| HostSummary { id: "mini".into(), label: "Mac mini".into(), kind: HostKind::Ssh, status: HostStatus::Starting, detail: None, platforms: vec![], incomplete, ios_input: None };
        assert_eq!(host_status(&host(vec![])), "Finding devices…");
        assert_eq!(incomplete_note(&host(vec![])), None);
        assert_eq!(incomplete_note(&host(vec![Platform::Android])).unwrap(), "Android list on Mac mini may be incomplete.");
        assert_eq!(incomplete_note(&host(vec![Platform::Ios, Platform::Android])).unwrap(), "iOS and Android lists on Mac mini may be incomplete.");
    }

    #[test]
    fn a_rotation_turns_a_quarter_at_a_time_and_ios_offers_no_notification_permission() {
        assert_eq!(rotated(None), Orientation::LandscapeLeft);
        assert_eq!(rotated(Some(Orientation::LandscapeRight)), Orientation::Portrait);
        let offers = |platform| permissions(platform).iter().any(|(permission, _)| *permission == Permission::Notifications);
        assert!(offers(Platform::Android) && !offers(Platform::Ios));
    }

    #[test]
    fn locations_app_ids_and_links_are_checked_before_they_are_sent() {
        assert_eq!(parse_location("37.77", "-122.41"), Some((37.77, -122.41)));
        for (latitude, longitude) in [("91", "0"), ("", "1"), ("north", "1"), ("inf", "1")] {
            assert_eq!(parse_location(latitude, longitude), None);
        }
        assert!(valid_app_id("com.example.app") && !valid_app_id("-rf") && !valid_app_id("a b") && !valid_app_id("a..b"));
        assert!(valid_url("https://example.com/a?b=c") && valid_url("myapp://open/item"));
        assert!(!valid_url("javascript:alert(1)") && !valid_url("not a link") && !valid_url("https:"));
    }

    #[test]
    fn a_new_ssh_source_says_what_is_wrong_before_it_is_tested() {
        let draft = Draft { label: "Mac mini".into(), target: "me@mini".into(), ..Draft::default() };
        assert_eq!(draft.problem(), None);
        let said = |change: fn(&mut Draft), word: &str| {
            let mut draft = draft.clone();
            change(&mut draft);
            assert!(draft.problem().is_some_and(|problem| problem.contains(word)), "{word}: {draft:?}");
        };
        said(|draft| draft.target = "-oProxyCommand=x".into(), "SSH alias");
        said(|draft| draft.target = "mini; rm".into(), "SSH alias");
        said(|draft| draft.port = "70000".into(), "port");
        said(|draft| draft.identity = "id_ed25519".into(), "key file");
        said(|draft| draft.label = " ".into(), "name");
    }

    #[test]
    fn versions_are_shown_by_tool_name_for_one_host() {
        let version = |host: &str, tool: &str| ToolVersion { host: host.into(), tool: tool.into(), version: None, path: None };
        let versions = [version("local", "adb"), version("local", "axe"), version("mini", "xcode")];
        assert_eq!(version_rows(&versions, "local").iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["adb", "AXe"]);
    }
}
