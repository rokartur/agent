//! Text the user has typed and not sent or saved yet: a composer's message, a file in the editor. Each has a writer that
//! saves it a moment after it changes, one save at a time, and `flush` saves what is left before the app quits, a session
//! starts or a conversation moves to another window.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, EntityId, Global, Task};

/// The longest a crash can take back while the user types without a pause.
const DELAY: Duration = Duration::from_millis(120);

type Flush = Rc<dyn Fn(&mut App) -> Task<Result<(), String>>>;

/// The writers with something to save. They hold their writer, so a draft outlives the view it was typed in.
#[derive(Default)]
struct Pending(BTreeMap<EntityId, Flush>);

impl Global for Pending {}

/// Saves every draft that is not saved; the first failure is the answer, after all were tried.
pub fn flush(cx: &mut App) -> Task<Result<(), String>> {
    let writers: Vec<Flush> = cx.default_global::<Pending>().0.values().cloned().collect();
    let saves: Vec<_> = writers.iter().map(|flush| flush(cx)).collect();
    cx.background_spawn(async move {
        let mut done = Ok(());
        for save in saves {
            done = done.and(save.await);
        }
        done
    })
}

/// Whether something is not saved yet.
#[cfg(all(target_os = "macos", not(test)))]
pub fn pending(cx: &App) -> bool {
    cx.try_global::<Pending>().is_some_and(|pending| !pending.0.is_empty())
}

/// Keeps `flush` for the next one of all drafts, until `release` with the same `id`: for a draft with its own way to be
/// saved.
pub fn hold(id: EntityId, flush: impl Fn(&mut App) -> Task<Result<(), String>> + 'static, cx: &mut App) {
    cx.default_global::<Pending>().0.insert(id, Rc::new(flush));
}

pub fn release(id: EntityId, cx: &mut App) {
    cx.default_global::<Pending>().0.remove(&id);
}

/// Saves the draft that is the first argument over the saved one, the second.
type Save<T> = Rc<dyn Fn(&T, &T, &mut App) -> Task<Result<(), String>>>;

pub struct Writer<T> {
    saved: T,
    latest: T,
    save: Save<T>,
    /// Held during a save.
    turn: Arc<async_lock::Mutex<()>>,
    /// A save is due within `DELAY`.
    due: bool,
}

/// A save failed; the draft stays pending and the next change or `flush` tries again.
pub struct Failed(pub String);

impl<T: 'static> gpui_kit::EventEmitter<Failed> for Writer<T> {}

impl<T: Clone + PartialEq + 'static> Writer<T> {
    pub fn new(saved: T, save: impl Fn(&T, &T, &mut App) -> Task<Result<(), String>> + 'static) -> Writer<T> {
        Writer { latest: saved.clone(), saved, save: Rc::new(save), turn: Arc::default(), due: false }
    }

    pub fn latest(&self) -> &T {
        &self.latest
    }

    /// Saves `next` within `DELAY`.
    pub fn update(&mut self, next: T, cx: &mut Context<Self>) {
        if self.latest == next {
            return;
        }
        self.latest = next;
        let this = cx.entity();
        cx.default_global::<Pending>().0.insert(this.entity_id(), Rc::new(move |cx| Writer::flush(&this, cx)));
        if !std::mem::replace(&mut self.due, true) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(DELAY).await;
                let saving = this.update(cx, |writer, cx| {
                    writer.due = false;
                    let this = cx.entity();
                    Writer::flush(&this, cx)
                });
                let Ok(saving) = saving else { return };
                if let Err(error) = saving.await {
                    let _ = this.update(cx, |_, cx| cx.emit(Failed(error)));
                }
            })
            .detach();
        }
    }

    /// Saves now what is not saved, and whatever changes meanwhile.
    pub fn flush(this: &Entity<Self>, cx: &mut App) -> Task<Result<(), String>> {
        // Not read here: `update` calls it from inside the writer.
        let this = this.clone();
        cx.spawn(async move |cx| {
            let turn = this.read_with(cx, |writer, _| writer.turn.clone());
            let _turn = turn.lock().await;
            loop {
                let Some((next, saving)) = this.update(cx, |writer, cx| {
                    let next = (writer.saved != writer.latest).then(|| writer.latest.clone())?;
                    let saving = (writer.save.clone())(&next, &writer.saved, cx);
                    Some((next, saving))
                }) else {
                    break;
                };
                saving.await?;
                this.update(cx, |writer, _| writer.saved = next);
            }
            cx.update(|cx| cx.default_global::<Pending>().0.remove(&this.entity_id()));
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn a_draft_is_saved_once_after_a_pause_and_flush_takes_the_last_letter(cx: &mut TestAppContext) {
        let writes: Rc<RefCell<Vec<(String, String)>>> = Rc::default();
        let log = writes.clone();
        let writer = cx.new(|_| {
            Writer::new(String::new(), move |next: &String, before: &String, _| {
                log.borrow_mut().push((next.clone(), before.clone()));
                Task::ready(Ok(()))
            })
        });
        for text in ["a", "ab", "abc"] {
            writer.update(cx, |writer, cx| writer.update(text.into(), cx));
        }
        assert!(writes.borrow().is_empty());
        cx.executor().advance_clock(DELAY);
        cx.run_until_parked();
        assert_eq!(*writes.borrow(), [("abc".into(), String::new())]);
        writer.update(cx, |writer, cx| writer.update("abcd".into(), cx));
        // The view is gone; its draft is not.
        drop(writer);
        let saved = Rc::new(RefCell::new(None));
        let told = saved.clone();
        cx.update(|cx| {
            let flushed = flush(cx);
            cx.spawn(async move |_| *told.borrow_mut() = Some(flushed.await)).detach();
        });
        cx.run_until_parked();
        assert_eq!(writes.borrow().last().unwrap().0, "abcd");
        assert_eq!(*saved.borrow(), Some(Ok(())));
        assert!(cx.update(|cx| cx.default_global::<Pending>().0.is_empty()));
    }

    #[gpui_kit::test]
    fn a_failed_save_is_tried_again(cx: &mut TestAppContext) {
        let broken = Rc::new(std::cell::Cell::new(true));
        let fails = broken.clone();
        let writer = cx.new(|_| Writer::new(0, move |_: &i32, _: &i32, _| Task::ready(if fails.get() { Err("full".to_string()) } else { Ok(()) })));
        writer.update(cx, |writer, cx| writer.update(1, cx));
        cx.executor().advance_clock(DELAY);
        cx.run_until_parked();
        assert_eq!(writer.read_with(cx, |writer, _| writer.saved), 0);
        broken.set(false);
        cx.update(flush).detach();
        cx.run_until_parked();
        assert_eq!(writer.read_with(cx, |writer, _| writer.saved), 1);
    }
}
