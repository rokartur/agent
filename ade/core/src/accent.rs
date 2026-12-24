//! The OS accent color as `0xRRGGBB`, for the text selection and focus.

#[cfg(target_os = "macos")]
pub fn system() -> Option<u32> {
    use objc2_app_kit::{NSColor, NSColorSpace};
    let color = NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some(rgb(color.redComponent(), color.greenComponent(), color.blueComponent()))
}

#[cfg(target_os = "windows")]
pub fn system() -> Option<u32> {
    // 0xAABBGGRR, the color Settings > Personalization > Colors shows.
    let abgr = windows_registry::CURRENT_USER.open(r"Software\Microsoft\Windows\DWM").ok()?.get_u32("AccentColor").ok()?;
    Some(((abgr & 0xff) << 16) | (abgr & 0xff00) | ((abgr >> 16) & 0xff))
}

/// Linux answers through the async settings portal, see `portal`.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn system() -> Option<u32> {
    None
}

#[cfg(target_os = "linux")]
pub async fn portal() -> Option<u32> {
    let color = ashpd::desktop::settings::Settings::new().await.ok()?.accent_color().await.ok()?;
    let channels = [color.red(), color.green(), color.blue()];
    // The portal reports an unset accent as channels outside 0..=1.
    channels.iter().all(|channel| (0.0..=1.0).contains(channel)).then(|| rgb(channels[0], channels[1], channels[2]))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rgb(red: f64, green: f64, blue: f64) -> u32 {
    let channel = |value: f64| (value.clamp(0., 1.) * 255.).round() as u32;
    (channel(red) << 16) | (channel(green) << 8) | channel(blue)
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_accent_is_the_color_of_the_registry() {
        // `AccentColor    REG_DWORD    0xffd47800`: alpha, blue, green, red. No value means no accent.
        let query = std::process::Command::new("reg").args(["query", r"HKCU\Software\Microsoft\Windows\DWM", "/v", "AccentColor"]).output().unwrap();
        let text = String::from_utf8_lossy(&query.stdout).into_owned();
        let value = text.split_whitespace().last().and_then(|word| u32::from_str_radix(word.strip_prefix("0x")?, 16).ok());
        let [red, green, blue, _] = value.unwrap_or_default().to_le_bytes();
        assert_eq!(super::system(), value.map(|_| u32::from_be_bytes([0, red, green, blue])), "{text}");
    }
}

/// Against a portal of the test's own on a bus of its own: a desktop's accent is the user's.
#[cfg(all(test, target_os = "linux"))]
mod portal_tests {
    use ashpd::zbus;
    use std::process::{Command, Stdio};

    struct Portal(Vec<f64>);

    #[zbus::interface(name = "org.freedesktop.portal.Settings", crate = "ashpd::zbus")]
    impl Portal {
        /// The portal wraps what it read in a second variant.
        fn read(&self, namespace: &str, key: &str) -> zbus::OwnedVariant {
            assert_eq!((namespace, key), ("org.freedesktop.appearance", "accent-color"));
            zbus::Variant::new(zbus::Variant::from((self.0[0], self.0[1], self.0[2]))).try_into().unwrap()
        }

        #[zbus(property, name = "version")]
        fn version(&self) -> u32 {
            2
        }
    }

    #[test]
    fn the_accent_is_the_color_of_the_settings_portal() {
        const COLOR: &str = "ADE_TEST_PORTAL_COLOR";
        // The bus is named in the environment, so each color has a process of its own: this test again.
        if let Ok(color) = std::env::var(COLOR) {
            let channels = color.split(' ').map(|channel| channel.parse().unwrap()).collect();
            let portal = zbus::conn::Builder::session().name("org.freedesktop.portal.Desktop").serve_at("/org/freedesktop/portal/desktop", Portal(channels));
            return async_io::block_on(async {
                let _portal = portal.build().await.unwrap();
                println!("accent: {:06x?}", super::portal().await);
            });
        }
        // An unset accent has channels outside 0 to 1.
        for (color, accent) in [("0 0.47 0.831", "accent: Some(0078d4)"), ("-1 -1 -1", "accent: None")] {
            let mut test = Command::new("dbus-run-session");
            test.arg("--").arg(std::env::current_exe().unwrap()).args(["the_accent_is_the_color_of_the_settings_portal", "--nocapture"]);
            let run = test.env(COLOR, color).stdin(Stdio::null()).output().unwrap();
            let text = String::from_utf8_lossy(&run.stdout);
            assert!(run.status.success() && text.contains(accent), "{color}: {text}{}", String::from_utf8_lossy(&run.stderr));
        }
    }
}
