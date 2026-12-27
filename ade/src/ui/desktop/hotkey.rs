//! The snapshot shortcut (`snapshot-hotkey.ts`): two modifiers pressed together take a picture of the window in front of
//! any app and put it in the draft of the session on screen, with a small copy of it flying there.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use ade_host::media;
use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, AnyElement, App, Bounds, Context, Global, Image, Pixels, Size, Subscription, Task, Window, WindowId, div, img, point, px, size};

use super::Desktop;
use super::linked::composer_draft;
use super::snapshots::{self, Captured};
use crate::host;
use crate::look::look;
use crate::ui::composer::attachments::{Sized, Source, attach_to_composer};
use crate::ui::data;
use crate::ui::kit::motion::easing;
use crate::ui::kit::toast_stack::{Toast, show};
use crate::ui::nav::{self, Go};

/// The order of the calls to the host: registering, a pause while a shortcut is recorded and the end never overtake each
/// other.
#[derive(Default)]
struct Turn(Arc<async_lock::Mutex<()>>);

impl Global for Turn {}

/// Has the host listen for `modifiers` pressed together, or stop with none.
pub fn watch(modifiers: Vec<String>, cx: &mut App) -> Task<Result<(), String>> {
    let turn = cx.default_global::<Turn>().0.clone();
    cx.spawn(async move |cx| {
        let _turn = turn.lock().await;
        cx.update(|cx| host::call(move |app| media::snapshot_watch(app.caller("main"), modifiers), cx)).await
    })
}

fn failed(error: String, window: &mut Window, cx: &mut App) {
    show(Toast::error("SnapShots").description(error), window, cx);
}

/// Listens in the main window of a Mac for as long as the subscription lives.
pub fn listen(window: &mut Window, cx: &mut Context<Desktop>) -> Option<Subscription> {
    if !cfg!(target_os = "macos") || host::label(window, cx) != "main" {
        return None;
    }
    let hears = host::on_in("snapshot-ready", window, cx, |_, _: (), window, cx| receive(window, cx));
    let choices = snapshots::preferences(cx);
    if choices.enabled {
        let watching = watch(choices.shortcut.to_vec(), cx);
        cx.spawn_in(window, async move |_, cx| {
            if let Err(error) = watching.await {
                let _ = cx.update(|window, cx| {
                    snapshots::update_preferences(|choices| choices.enabled = false, cx);
                    failed(error, window, cx);
                });
            }
        })
        .detach();
    }
    cx.on_release(|_, cx| watch(Vec::new(), cx).detach()).detach();
    Some(hears)
}

fn receive(window: &mut Window, cx: &mut Context<Desktop>) {
    let choices = snapshots::preferences(cx);
    if !choices.enabled {
        return;
    }
    snapshots::play(&choices);
    let taken = host::call(move |app| media::snapshot_take(app.caller("main"), choices.flash, choices.include_accessibility), cx);
    cx.spawn_in(window, async move |_, cx| {
        let attached = async {
            let files = Captured::read(taken.await?)?;
            let local = cx.update(|window, cx| {
                // Turned off meanwhile, the picture goes nowhere.
                if !snapshots::preferences(cx).enabled {
                    return None;
                }
                let front = nav::shown(window, cx).read(cx).session.clone();
                // An outside picture stays on this computer, even when the last visit was to a session of another one.
                Some(front.filter(|id| data::session(id, cx).is_some_and(|session| session.remote_host.is_none() && session.remote_cwd.is_none() && session.transfer.is_none() && !session.command.iter().any(|arg| arg == "--on"))))
            });
            let Some(local) = local.map_err(|error| error.to_string())? else { return Ok(()) };
            let id = match local {
                Some(id) => id,
                None => super::arrivals::start_session(String::new(), Some(Vec::new()), cx).await?,
            };
            let _ = cx.update(|window, cx| {
                nav::go(Go::Session(id.clone()), window, cx);
                attach(&id, files, window, cx);
            });
            Ok::<(), String>(())
        };
        if let Err(error) = attached.await {
            let _ = cx.update(|window, cx| failed(error, window, cx));
        }
    })
    .detach();
}

/// Adds captured files to the draft of a session, and shows the picture on its way there.
fn attach(id: &str, files: Vec<Captured>, window: &mut Window, cx: &mut App) {
    let picture = files.iter().find(|file| file.mime == "image/png").cloned();
    let files = files.into_iter().map(|file| (Sized { name: file.name, size: file.bytes.len() as u64, kind: file.mime }, Source::Bytes(file.bytes.into()))).collect();
    attach_to_composer(id, files, cx);
    let id = id.to_string();
    // After the frame in which the session's composer shows.
    window.on_next_frame(move |window, cx| {
        let place = composer_draft(&id, cx).and_then(|draft| draft.place);
        if let (Some(picture), Some(place)) = (picture, place) {
            fly(&picture, place, window, cx);
        }
    });
}

const FLIGHT: Duration = Duration::from_millis(420);
/// Where on its way the picture is whole.
const ARRIVED: f32 = 0.21;

/// A picture on its way to a composer. It is short lived: nothing keeps the captured image.
struct Flight {
    number: u64,
    image: Arc<Image>,
    size: Size<Pixels>,
    to: Bounds<Pixels>,
}

#[derive(Default)]
struct Flights {
    last: u64,
    by_window: HashMap<WindowId, Flight>,
}

impl Global for Flights {}

/// Shows `picture` flying from the middle of the window to the composer at `to`, unless the settings turn that off.
pub fn fly(picture: &Captured, to: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    if !snapshots::preferences(cx).animations || look(cx).reduced_motion {
        return;
    }
    let dimensions = image::ImageReader::new(Cursor::new(&picture.bytes)).with_guessed_format().ok().and_then(|reader| reader.into_dimensions().ok());
    let (Some(image), Some((width, height))) = (picture.image(), dimensions) else { return };
    snapshots::told_test("flight");
    let flights = cx.default_global::<Flights>();
    flights.last += 1;
    let (number, id) = (flights.last, window.window_handle().window_id());
    flights.by_window.insert(id, Flight { number, image: Arc::new(image), size: fitted(width as f32, height as f32, window.viewport_size()), to });
    window.refresh();
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(FLIGHT).await;
            let _ = cx.update(|window, cx| {
                let flights = cx.global_mut::<Flights>();
                if flights.by_window.get(&id).is_some_and(|flight| flight.number == number) {
                    flights.by_window.remove(&id);
                    window.refresh();
                }
            });
        })
        .detach();
}

/// `max-width: min(36vw, 360px); max-height: 30vh`, in the picture's own proportions.
fn fitted(width: f32, height: f32, window: Size<Pixels>) -> Size<Pixels> {
    let scale = ((f32::from(window.width) * 0.36).min(360.) / width).min(f32::from(window.height) * 0.3 / height).min(1.);
    size(px(width * scale), px(height * scale))
}

/// How far, how large and how clear the picture is at `done` of its way: it comes up in place, then shrinks into the
/// composer.
fn frame(done: f32) -> (f32, f32, f32) {
    if done < ARRIVED {
        let up = done / ARRIVED;
        return (0., 0.84 + 0.16 * up, up);
    }
    let away = (done - ARRIVED) / (1. - ARRIVED);
    (away, 1. - 0.84 * away, 1. - away)
}

/// The picture that flies in this window now, to draw over everything.
pub fn flight(window: &Window, cx: &App) -> Option<AnyElement> {
    let Flight { number, image, size: whole, to } = cx.try_global::<Flights>()?.by_window.get(&window.window_handle().window_id())?;
    let middle = point(window.viewport_size().width / 2., window.viewport_size().height / 2.);
    let end = point(to.left() + (to.size.width / 2.).min(px(80.)), to.center().y);
    let (whole, curve) = (*whole, easing([0.25, 0.68, 0.33, 1.]));
    let picture = div().data("snapshot-animation", "").absolute().rounded(px(9.)).shadow(vec![gpui_kit::BoxShadow {
        color: gpui_kit::black().opacity(0.267),
        offset: point(px(0.), px(6.)),
        blur_radius: px(26.),
        spread_radius: px(0.),
        inset: false,
    }]);
    let moved = picture.child(img(image.clone()).size_full().rounded(px(9.))).with_animation(("snapshot-flight", *number), Animation::new(FLIGHT).with_easing(move |t| curve.sample(t)), move |picture, done| {
        let (way, scale, clear) = frame(done);
        let now = size(whole.width * scale, whole.height * scale);
        let at = point(middle.x + (end.x - middle.x) * way - now.width / 2., middle.y + (end.y - middle.y) * way - now.height / 2.);
        picture.left(at.x).top(at.y).w(now.width).h(now.height).opacity(clear)
    });
    Some(moved.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_proportions_and_ends_small_in_the_composer() {
        let window = size(px(1000.), px(800.));
        assert_eq!(fitted(2000., 1000., window), size(px(360.), px(180.)));
        assert_eq!(fitted(100., 1000., window), size(px(24.), px(240.)));
        assert_eq!(fitted(40., 30., window), size(px(40.), px(30.)));
        assert_eq!(frame(0.), (0., 0.84, 0.));
        assert_eq!(frame(ARRIVED), (0., 1., 1.));
        let (way, scale, clear) = frame(1.);
        assert!(way == 1. && (scale - 0.16).abs() < 1e-5 && clear == 0.);
    }
}
