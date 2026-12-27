//! The device panel's types, as the window and the agents see them. The phone page's TypeScript follows them through
//! `ade/web/src/device-bindings.ts`; the agent tools of `agent.rs` keep T3 Code's own JSON shapes.

use serde::{Deserialize, Serialize};

/// This computer, as a device host.
pub const LOCAL: &str = "local";
pub const LOCAL_LABEL: &str = "This machine";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Ios,
    Android,
}

impl Platform {
    pub fn name(self) -> &'static str {
        match self {
            Platform::Ios => "iOS",
            Platform::Android => "Android",
        }
    }
}

/// A simulator, an emulator or a connected phone on one host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DeviceSummary {
    pub host: String,
    /// A simulator's UDID, an adb serial, or the name of an emulator image (AVD) that is not running.
    pub id: String,
    pub platform: Platform,
    pub name: String,
    /// The OS version, such as `18.2` or `15`; empty when the host did not say.
    pub version: String,
    pub booted: bool,
    /// A phone or tablet, not a simulator or emulator. It is never powered off from here.
    pub physical: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct PlatformAvailability {
    pub platform: Platform,
    pub available: bool,
    /// Why it is not available, in words that say what to install.
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum HostKind {
    Local,
    Ssh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum HostStatus {
    /// Device support is off: nothing runs.
    Disabled,
    /// Not listed yet.
    Idle,
    Starting,
    Ready,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct HostSummary {
    pub id: String,
    pub label: String,
    pub kind: HostKind,
    pub status: HostStatus,
    /// What failed, or a warning about an incomplete list.
    pub detail: Option<String>,
    pub platforms: Vec<PlatformAvailability>,
    /// Platforms whose list may be incomplete: a tool answered with an error.
    pub incomplete: Vec<Platform>,
    /// The program that taps and types on this host's iOS Simulators (`axe` or `idb`); None makes them view only.
    pub ios_input: Option<String>,
}

/// A device open in a thread's Device panel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DeviceSession {
    pub thread: String,
    pub host: String,
    pub device: String,
    /// The id it was opened by, when starting gave it another: an emulator image becomes `emulator-5554`.
    pub opened_as: Option<String>,
    pub platform: Platform,
    /// Unix milliseconds.
    pub opened_at: u64,
    /// Opened by an agent's `device_open`, which floats it over the chat.
    pub by_agent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Booting {
    pub device: DeviceSummary,
    pub thread: String,
}

/// A configured source of devices beside this computer. Expo Simulators and Simlock pools, which T3 Code also
/// offers, stream through T3's own device hub and are not offered here (`plans/ade-t3-evidence/devices.md`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HostConfig {
    /// Simulators and emulators of another macOS or Linux machine, over `ssh` with the user's keys.
    Ssh {
        id: String,
        label: String,
        /// An alias of `~/.ssh/config` or `user@host`.
        target: String,
        identity_file: Option<String>,
        port: Option<u16>,
    },
}

impl HostConfig {
    pub fn id(&self) -> &str {
        match self {
            HostConfig::Ssh { id, .. } => id,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            HostConfig::Ssh { label, .. } => label,
        }
    }
}

/// Everything the Device panel and the settings page show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct DeviceState {
    /// "Use devices": until it is on, no device tool runs and nothing is listed.
    pub enabled: bool,
    /// "Agents can use devices". Applies to agent sessions started after it changes.
    pub agent_access: bool,
    pub onboarding_completed: bool,
    pub hosts: Vec<HostSummary>,
    pub devices: Vec<DeviceSummary>,
    pub sessions: Vec<DeviceSession>,
    pub booting: Vec<Booting>,
    pub sources: Vec<HostConfig>,
    /// Unix milliseconds of the last listing; None before the first.
    pub listed_at: Option<u64>,
    /// A problem with the settings file, such as a broken `devices.json`, which keeps devices off.
    pub notice: Option<String>,
    pub revision: u64,
}

/// A change to the device settings; a field left out stays.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct DeviceConfigure {
    pub enabled: Option<bool>,
    pub agent_access: Option<bool>,
    pub onboarding_completed: Option<bool>,
}

/// One step of a host's connection test.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct HostCheck {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct HostTest {
    pub ok: bool,
    pub checks: Vec<HostCheck>,
    pub platforms: Vec<PlatformAvailability>,
    /// For `device_host_save`, only when every required check passed. A failed test saves nothing.
    pub ticket: Option<String>,
    /// What failed and how to go on.
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKey {
    Enter,
    Backspace,
    Delete,
    Tab,
    Escape,
    Space,
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum DeviceButton {
    Home,
    /// Android only.
    Back,
    /// Android's overview of recent apps.
    Recents,
    /// Sleep and wake, or the iPhone's side button.
    Lock,
    VolumeUp,
    VolumeDown,
}

/// A gesture or key on a device's screen. Points are fractions of the screen, from the top left, so they hold at
/// any size the window draws it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceInput {
    Tap {
        x: f64,
        y: f64,
    },
    /// A touch held for `ms` milliseconds.
    Press {
        x: f64,
        y: f64,
        ms: u32,
    },
    Swipe {
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        ms: u32,
    },
    Text {
        text: String,
    },
    Key {
        key: DeviceKey,
    },
    Button {
        button: DeviceButton,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    Small,
    Default,
    Large,
    ExtraLarge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Toggle {
    ReduceMotion,
    IncreaseContrast,
    NetworkEnabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    Portrait,
    LandscapeLeft,
    PortraitUpsideDown,
    LandscapeRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Camera,
    Microphone,
    Photos,
    Contacts,
    Calendar,
    Reminders,
    Location,
    Notifications,
    Motion,
    MediaLibrary,
    Faceid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Grant,
    Revoke,
    Reset,
}

/// What the Tools drawer changes on a device. Each runs one typed command, never a shell line from the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceAction {
    SetAppearance {
        value: Appearance,
    },
    SetTextSize {
        value: TextSize,
    },
    SetToggle {
        setting: Toggle,
        value: bool,
    },
    SetOrientation {
        value: Orientation,
    },
    SetLocation {
        latitude: f64,
        longitude: f64,
    },
    ClearLocation,
    SetPermission {
        app_id: String,
        permission: Permission,
        decision: Decision,
    },
    OpenUrl {
        url: String,
    },
    LaunchApp {
        app_id: String,
    },
    TerminateApp {
        app_id: String,
    },
    /// iOS Simulators: a remote notification. `payload` is a JSON object with `aps`, or plain alert text.
    SendPush {
        app_id: String,
        payload: String,
    },
}

impl DeviceAction {
    /// The key `DeviceDetail::supports` lists it under.
    pub fn key(&self) -> String {
        match self {
            DeviceAction::SetToggle { setting, .. } => format!("set_toggle:{}", toggle_key(*setting)),
            other => serde_json::to_value(other).ok().and_then(|value| value["type"].as_str().map(String::from)).unwrap_or_default(),
        }
    }
}

pub fn toggle_key(toggle: Toggle) -> &'static str {
    match toggle {
        Toggle::ReduceMotion => "reduce_motion",
        Toggle::IncreaseContrast => "increase_contrast",
        Toggle::NetworkEnabled => "network_enabled",
    }
}

/// The settings a device reported; a field it did not report is None.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct DeviceSettings {
    pub appearance: Option<Appearance>,
    pub text_size: Option<TextSize>,
    pub reduce_motion: Option<bool>,
    pub increase_contrast: Option<bool>,
    pub network_enabled: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct ForegroundApp {
    pub id: String,
}

/// What the device can take from here: the window hides what is missing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct InputSupport {
    pub touch: bool,
    pub text: bool,
    pub buttons: Vec<DeviceButton>,
    pub rotate: bool,
    pub power_off: bool,
    /// Why touch is missing, such as "Taps on iOS Simulators need AXe".
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct DeviceDetail {
    pub host: String,
    pub device: String,
    pub platform: Platform,
    pub settings: DeviceSettings,
    pub foreground_app: Option<ForegroundApp>,
    /// The `DeviceAction::key`s this device takes.
    pub supports: Vec<String>,
    pub input: InputSupport,
    /// Unix milliseconds.
    pub read_at: u64,
}

/// What a stream says beside its frames.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StreamEvent {
    /// The screen's size in pixels changed, such as on a rotation.
    Size {
        width: u32,
        height: u32,
    },
    /// A capture failed; the stream retries on its own.
    Stalled {
        reason: String,
    },
    Resumed,
    /// The stream stopped; `reason` is set when it did not stop on request.
    Ended {
        reason: Option<String>,
    },
}

/// One version of a device tool on one host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct ToolVersion {
    pub host: String,
    /// `xcode`, `adb`, `emulator`, `axe` or `idb`.
    pub tool: String,
    /// The version line the tool printed; None when it is not installed there.
    pub version: Option<String>,
    pub path: Option<String>,
}

/// A screenshot taken for the window or an agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Screenshot {
    pub width: u32,
    pub height: u32,
    /// Where it was saved, when the window asked to save it.
    pub path: Option<String>,
}
