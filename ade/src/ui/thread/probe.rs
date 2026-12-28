//! What the end to end tests ask of a page inside a transcript, by the title of its frame: the value of a script in the
//! page or in the document its frame shows, which the page itself cannot reach, and a click there as a hand makes it.
//! Only a build with the `driver` feature has it.

use std::ptr::NonNull;

use block2::RcBlock;
use gpui_kit::{App, Entity, Global, SharedString, WeakEntity};
use gpui_webview::WebView;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, Message as _, msg_send};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{CGEvent, CGScrollEventUnit};
use objc2_foundation::{NSArray, NSError, NSPoint, NSString};
use objc2_web_kit::{WKContentWorld, WKFrameInfo, WKWebView};
use wry::WebViewExtMacOS as _;

#[derive(Default)]
struct Shown(Vec<(SharedString, WeakEntity<WebView>)>);

impl Global for Shown {}

pub fn keep(name: impl Into<SharedString>, view: &Entity<WebView>, cx: &mut App) {
    let shown = &mut cx.default_global::<Shown>().0;
    shown.retain(|(_, view)| view.upgrade().is_some());
    shown.push((name.into(), view.downgrade()));
}

/// The last page called `name`.
fn page(name: &str, cx: &mut App) -> Option<Retained<WKWebView>> {
    let view = cx.default_global::<Shown>().0.iter().rev().filter(|(own, _)| own == name).find_map(|(_, view)| view.upgrade())?;
    let view = view.read(cx).raw().webview();
    let view: &WKWebView = &view;
    Some(view.retain())
}

fn evaluate(view: &WKWebView, script: &str, frame: Option<&WKFrameInfo>, said: async_channel::Sender<Result<String, String>>) {
    let done = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
        // SAFETY: the web view gives one of the two, alive for this call.
        let (value, error) = unsafe { (value.as_ref(), error.as_ref()) };
        let result = match (value.and_then(|value| value.downcast_ref::<NSString>()), error) {
            (Some(value), _) => Ok(value.to_string()),
            (None, Some(error)) => Err(format!("{:?}", error.userInfo())),
            (None, None) => Err("the script gave no text".into()),
        };
        let _ = said.try_send(result);
    });
    let script = NSString::from_str(&format!("JSON.stringify(({script}) ?? null)"));
    let main = MainThreadMarker::new().expect("the driver runs on the main thread");
    // SAFETY: plain calls on the main thread; the block is copied by the web view.
    unsafe { view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(&script, frame, &WKContentWorld::pageWorld(main), Some(&done)) };
}

/// The value of `script` as JSON, `inside` in the first frame of the page.
pub fn run(name: &str, script: &str, inside: bool, cx: &mut App) -> Option<async_channel::Receiver<Result<String, String>>> {
    let view = page(name, cx)?;
    let (said, result) = async_channel::bounded(1);
    if !inside {
        evaluate(&view, script, None, said);
        return Some(result);
    }
    let (of, script) = (view.clone(), script.to_string());
    let framed = RcBlock::new(move |tree: *mut NSObject| {
        // SAFETY: WebKit's own `_WKFrameTreeNode`, alive for this call: `childFrames` is an array of them and `info` a
        // `WKFrameInfo`.
        let frame = unsafe {
            NonNull::new(tree).and_then(|tree| {
                let children: Retained<NSArray<NSObject>> = msg_send![tree.as_ref(), childFrames];
                let first = children.firstObject()?;
                let info: Option<Retained<WKFrameInfo>> = msg_send![&*first, info];
                info
            })
        };
        match frame {
            Some(frame) => evaluate(&of, &script, Some(&frame), said.clone()),
            None => drop(said.try_send(Err("the page has no frame".into()))),
        }
    });
    // SAFETY: a call of WebKit's own that every macOS we run the tests on has; the block is copied.
    let _: () = unsafe { msg_send![&*view, _frames: &*framed] };
    Some(result)
}

/// Presses the left button at a point of the page, which then counts as the user's own click.
pub fn click(name: &str, x: f64, y: f64, cx: &mut App) -> Option<()> {
    let view = page(name, cx)?;
    let window = view.window()?;
    window.makeFirstResponder(Some(&view));
    let place = view.convertPoint_toView(NSPoint::new(x, y), None);
    let event = |kind, count, pressure| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            place,
            NSEventModifierFlags::empty(),
            0.,
            window.windowNumber(),
            None,
            0,
            count,
            pressure,
        )
    };
    view.mouseMoved(&*event(NSEventType::MouseMoved, 0, 0.)?);
    view.mouseDown(&*event(NSEventType::LeftMouseDown, 1, 1.)?);
    view.mouseUp(&*event(NSEventType::LeftMouseUp, 1, 0.)?);
    Some(())
}

/// Turns the wheel by `by` px, down is positive, over a point of the page.
pub fn wheel(name: &str, x: f64, y: f64, by: i32, cx: &mut App) -> Option<()> {
    let view = page(name, cx)?;
    let place = view.convertPoint_toView(NSPoint::new(x, y), None);
    let event = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 1, -by, 0, 0)?;
    // An event made here has no window: AppKit then gives its place on the screen, which WebKit takes for one in the
    // window. The first point tells how high the screen is.
    CGEvent::set_location(Some(&event), CGPoint::new(0., 0.));
    let high = NSEvent::eventWithCGEvent(&event)?.locationInWindow().y;
    CGEvent::set_location(Some(&event), CGPoint::new(place.x, high - place.y));
    view.scrollWheel(&*NSEvent::eventWithCGEvent(&event)?);
    Some(())
}
