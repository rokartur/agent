//! Gives Agent the icon chosen on the appearance page: the Dock's and the app switcher's on macOS, that of every window
//! elsewhere. The host keeps the picture, so the next launch shows it before anything is drawn.

use ade_host::shell::AppHandle;
use gpui_kit::{App, AppContext as _, Global, Window};
#[cfg(not(target_os = "macos"))]
use image::RgbaImage;

use crate::host;
use crate::ui::appearance::icons::{self, Icon};
use crate::ui::appearance::{self, Appearance};

#[derive(Default)]
struct State {
    /// The icon the host was given last.
    given: Option<Icon>,
    /// One is being drawn or kept.
    busy: bool,
    #[cfg(not(target_os = "macos"))]
    shown: Shown,
}

impl Global for State {}

#[cfg(target_os = "macos")]
fn bundled() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"))
}

/// A bare `target/*/ade` has no bundle to take its Dock icon from; build.rs compiles Agent.app's when actool is
/// installed.
#[cfg(target_os = "macos")]
pub fn start(cx: &mut App) {
    if !bundled() {
        show(None, cx);
    }
}

/// Shows the icon kept by the last run, and from now on the one the settings have.
pub fn follow(cx: &mut App) {
    if let Some(png) = ade_host::app_icon::kept(&host::app(cx)) {
        show(Some(&png), cx);
    }
    // The kept picture is not of this icon if Agent quit too soon, and an update may have drawn the icon anew.
    cx.defer(next);
    cx.observe_global::<Appearance>(next).detach();
}

/// Gives Agent the icon the settings have, if it is another one. One after the other, so the icon chosen last is the
/// one that stays.
fn next(cx: &mut App) {
    let icon = appearance::appearance(cx).app_icon();
    let state = cx.default_global::<State>();
    if state.busy || state.given == Some(icon) {
        return;
    }
    state.busy = true;
    let (app, svg) = (host::app(cx), cx.svg_renderer());
    let kept = cx.background_spawn(async move {
        let png = if icon == Icon::OWN { None } else { Some(icons::png(&icons::icon(icon, cfg!(target_os = "macos"), &svg)?)?) };
        keep(&app, png)
    });
    cx.spawn(async move |cx| {
        let kept = kept.await;
        cx.update(|cx| {
            cx.default_global::<State>().busy = false;
            match kept {
                Ok(changed) => {
                    cx.default_global::<State>().given = Some(icon);
                    if let Some(png) = changed {
                        show(png.as_deref(), cx);
                    }
                }
                // The next change of any setting tries again, and so does the next start.
                Err(error) => eprintln!("ade: the app icon is not changed: {error}"),
            }
            if appearance::appearance(cx).app_icon() != icon {
                next(cx);
            }
        });
    })
    .detach();
}

/// What to show once `png` is kept, or None when it was kept already.
fn keep(app: &AppHandle, png: Option<Vec<u8>>) -> Result<Option<Option<Vec<u8>>>, String> {
    let changed = ade_host::app_icon::keep(app, png.as_deref())?;
    #[cfg(target_os = "macos")]
    if changed && !cfg!(test) {
        ade_host::app_icon::tell_dock();
    }
    Ok(changed.then_some(png))
}

/// Shows the picture, or the icon Agent comes with.
#[cfg(target_os = "macos")]
fn show(png: Option<&[u8]>, _: &mut App) {
    use objc2::AnyThread as _;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{MainThreadMarker, NSData, NSString};

    // A test's process is no app with an icon.
    if cfg!(test) {
        return;
    }
    let image = match png {
        Some(png) => NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png)),
        // The bare binary has no bundle to take its icon from.
        None => option_env!("ADE_DOCK_ICON").filter(|_| !bundled()).and_then(|file| NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(file))),
    };
    let app = NSApplication::sharedApplication(MainThreadMarker::new().expect("gpui runs on the main thread"));
    // SAFETY: the image is a plain one of AppKit's; without one the app has its bundle's icon.
    unsafe { app.setApplicationIconImage(image.as_deref()) };
}

/// Shows the picture on every window, or the icon Agent comes with.
#[cfg(not(target_os = "macos"))]
fn show(png: Option<&[u8]>, cx: &mut App) {
    let picture = png.and_then(|png| image::load_from_memory(png).ok()).map(|picture| picture.into_rgba8());
    let before = std::mem::replace(&mut cx.default_global::<State>().shown, Shown::new(picture));
    // The window the change was made in is being updated now, and would be left out.
    cx.defer(move |cx| {
        for window in cx.windows() {
            let _ = window.update(cx, |_, window, cx| opened(window, cx));
        }
        // No window has the one before any more.
        drop(before);
    });
}

/// Gives a window that was just opened the icon the others have.
#[cfg_attr(target_os = "macos", expect(unused_variables, reason = "the Dock has one icon for all"))]
pub fn opened(window: &Window, cx: &App) {
    #[cfg(not(target_os = "macos"))]
    if let Some(state) = cx.try_global::<State>() {
        state.shown.dress(window);
    }
}

/// The picture the windows have on X11. On Wayland there is no such thing: a compositor takes the desktop entry's.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct Shown(Option<RgbaImage>);

#[cfg(target_os = "linux")]
impl Shown {
    fn new(picture: Option<RgbaImage>) -> Shown {
        Shown(picture)
    }

    fn dress(&self, window: &Window) {
        use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let id = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Xlib(own)) => own.window as u32,
            Ok(RawWindowHandle::Xcb(own)) => own.window.get(),
            _ => return,
        };
        let own = crate::icon();
        let Some(picture) = self.0.as_ref().or(own.as_deref()) else { return };
        if let Err(error) = on_x11(id, &cardinals(picture)) {
            eprintln!("ade: the window's icon: {error}");
        }
    }
}

/// A picture as `_NET_WM_ICON` has it: its width, its height, and each pixel as alpha, red, green and blue.
#[cfg(target_os = "linux")]
fn cardinals(picture: &RgbaImage) -> Vec<u32> {
    let pixels = picture.pixels().map(|pixel| {
        let [r, g, b, a] = pixel.0;
        u32::from_be_bytes([a, r, g, b])
    });
    [picture.width(), picture.height()].into_iter().chain(pixels).collect()
}

#[cfg(target_os = "linux")]
fn on_x11(window: u32, icon: &[u32]) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
    use x11rb::wrapper::ConnectionExt as _;
    let (x, _) = x11rb::connect(None)?;
    let name = x.intern_atom(false, b"_NET_WM_ICON")?.reply()?.atom;
    x.change_property32(PropMode::REPLACE, window, name, AtomEnum::CARDINAL, icon)?.check()?;
    Ok(())
}

/// The windows' icon while it is not the program's own.
#[cfg(windows)]
#[derive(Default)]
struct Shown(Option<windows::Win32::UI::WindowsAndMessaging::HICON>);

#[cfg(windows)]
impl Shown {
    fn new(picture: Option<RgbaImage>) -> Shown {
        use windows::Win32::UI::WindowsAndMessaging::CreateIcon;
        let icon = picture.and_then(|mut picture| {
            picture.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
            let (width, height) = picture.dimensions();
            // Every pixel says itself how solid it is.
            let mask = vec![0_u8; (width.div_ceil(16) * 2 * height) as usize];
            // SAFETY: both pictures are as large as the size says.
            unsafe { CreateIcon(None, width as i32, height as i32, 1, 32, mask.as_ptr(), picture.as_raw().as_ptr()) }.inspect_err(|error| eprintln!("ade: the windows' icon: {error}")).ok()
        });
        Shown(icon)
    }

    fn dress(&self, window: &Window) {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{ICON_BIG, ICON_SMALL, SendMessageW, WM_SETICON};
        use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(RawWindowHandle::Win32(own)) = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) else { return };
        // Without one the window has that of its class, which is the program's.
        let icon = LPARAM(self.0.map_or(0, |icon| icon.0 as isize));
        for kind in [ICON_SMALL, ICON_BIG] {
            // SAFETY: a plain message to the app's own open window; the icon lives until no window has it.
            unsafe { SendMessageW(HWND(own.hwnd.get() as _), WM_SETICON, Some(WPARAM(kind as usize)), Some(icon)) };
        }
    }
}

#[cfg(windows)]
impl Drop for Shown {
    fn drop(&mut self) {
        if let Some(icon) = self.0.take() {
            // SAFETY: made by `new`, and no window has it any more.
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyIcon(icon) };
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn a_window_s_icon_is_its_size_and_then_its_pixels() {
    let picture = RgbaImage::from_fn(2, 1, |x, _| image::Rgba([1, 2, 3, 250 + x as u8]));
    assert_eq!(cardinals(&picture), [2, 1, 0xfa01_0203, 0xfb01_0203]);
}
