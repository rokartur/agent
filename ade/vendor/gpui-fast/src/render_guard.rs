//! Agent's addition: a view whose `render` panics is drawn as what the app shows for a failed view, and the rest of the
//! window goes on. See [`App::on_render_failure`].

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use crate::{AnyElement, App, EntityId, SharedString, Window};

type Failure = Rc<dyn Fn(EntityId, SharedString, &mut Window, &mut App) -> AnyElement>;

/// What draws a view that failed, when the app told so.
#[derive(Default)]
pub(crate) struct RenderFailure(Option<Failure>);

thread_local! {
    /// The views that failed with their panic's message, until they are retried.
    static FAILED: RefCell<HashMap<EntityId, SharedString>> = RefCell::default();
    static GUARDED: Cell<usize> = const { Cell::new(0) };
    /// The entities being updated when a render inside a guard panicked, to put back.
    static LEASED: RefCell<Vec<(EntityId, Box<dyn Any>)>> = const { RefCell::new(Vec::new()) };
}

/// Whether a panic of this thread now ends only the view that is being rendered. A panic hook asks it.
pub fn panics_are_caught() -> bool {
    GUARDED.get() > 0
}

/// Keeps an entity whose update a panic of a guarded render ended. Without a guard it is dropped as before.
pub(crate) fn keep_lease(id: EntityId, entity: Box<dyn Any>) {
    if panics_are_caught() {
        LEASED.with_borrow_mut(|leased| leased.push((id, entity)));
    }
}

impl App {
    /// Draws `show` in place of a view whose `render` panicked, given the view and the panic's message. The view is
    /// not rendered again before [`App::retry_render`]. It covers what `render` itself does, not the layout and paint of
    /// what it returned.
    pub fn on_render_failure(&mut self, show: impl Fn(EntityId, SharedString, &mut Window, &mut App) -> AnyElement + 'static) {
        self.render_failure = RenderFailure(Some(Rc::new(show)));
    }

    /// Renders a view whose `render` panicked anew.
    pub fn retry_render(&mut self, view: EntityId) {
        FAILED.with_borrow_mut(|failed| failed.remove(&view));
        self.notify(view);
    }
}

pub(crate) fn guarded(id: EntityId, window: &mut Window, cx: &mut App, render: impl FnOnce(&mut Window, &mut App) -> AnyElement) -> AnyElement {
    let Some(show) = cx.render_failure.0.clone() else { return render(window, cx) };
    if let Some(said) = FAILED.with_borrow(|failed| failed.get(&id).cloned()) {
        return show(id, said, window, cx);
    }
    let (ids, texts) = (window.element_id_stack.len(), window.text_style_stack.clone());
    let (rems, images) = (window.rem_size_override_stack.len(), window.image_cache_stack.len());
    let (updates, scopes) = (cx.pending_updates, cx.entities.access_scopes());
    GUARDED.set(GUARDED.get() + 1);
    let drawn = catch_unwind(AssertUnwindSafe(|| render(window, cx)));
    GUARDED.set(GUARDED.get() - 1);
    drawn.unwrap_or_else(|panic| {
        while window.element_id_stack.len() > ids {
            window.element_id_stack.pop();
        }
        window.text_style_stack = texts;
        window.rem_size_override_stack.truncate(rems);
        window.image_cache_stack.truncate(images);
        cx.pending_updates = updates;
        while cx.entities.access_scopes() > scopes {
            cx.entities.pop_access_scope();
        }
        for (id, entity) in LEASED.take() {
            cx.entities.put_back(id, entity);
        }
        let said = panic.downcast_ref::<&str>().map(|text| SharedString::from(*text)).or_else(|| panic.downcast_ref::<String>().map(SharedString::from));
        let said = said.unwrap_or_default();
        FAILED.with_borrow_mut(|failed| failed.insert(id, said.clone()));
        show(id, said, window, cx)
    })
}
