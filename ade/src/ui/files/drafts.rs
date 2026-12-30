//! What an editor keeps of an edit until its file has it (`editor-drafts.ts`, `file-remote-drafts.ts`): a recovery copy on
//! this computer, or for a file of another computer the text in memory alone, which never goes to a disk here.

use std::rc::Rc;
use std::sync::Arc;

use ade_core::store::EditorDraft;
use ade_host::files::{read_editor_draft, save_editor_draft};
use gpui_kit::prelude::*;
use gpui_kit::{App, AsyncApp, Entity, Global, Task};

use crate::host;
use crate::ui::drafts;

const LEFT: &str = "An unsaved remote edit remains in this window. Reopen the file to save it or review the unsaved edit here.";

type Save = Rc<dyn Fn(&mut App) -> Task<()>>;

enum Kind {
    Local {
        session: String,
        path: String,
        /// Of the copy on disk, None without one.
        revision: Option<String>,
        stored: Option<String>,
    },
    Remote {
        scope: String,
        /// Names the edit once its editor is gone; each time another number, so that an old dialog cannot drop a newer edit.
        id: u64,
        /// Saves it through its editor, while there is one.
        save: Option<Save>,
    },
}

pub struct Draft {
    kind: Kind,
    latest: Option<String>,
    /// Held during a write: the next one waits for its revision.
    turn: Arc<async_lock::Mutex<()>>,
}

/// The edits of files on other computers that are not saved there.
#[derive(Default)]
struct Kept {
    edits: Vec<Entity<Draft>>,
    last: u64,
}

impl Global for Kept {}

impl Draft {
    pub fn local(session: &str, path: &str, draft: Option<EditorDraft>, cx: &mut App) -> Entity<Draft> {
        let (stored, revision) = draft.map(|draft| (draft.text, draft.revision)).unzip();
        cx.new(|_| Draft { latest: stored.clone(), kind: Kind::Local { session: session.into(), path: path.into(), revision, stored }, turn: Arc::default() })
    }

    /// An edit in `scope`, or the one left there under `resume` with its text.
    pub fn remote(scope: &str, resume: Option<u64>, save: impl Fn(&mut App) -> Task<()> + 'static, cx: &mut App) -> Entity<Draft> {
        let save: Save = Rc::new(save);
        let left = resume.and_then(|id| waiting(Some(scope), cx).into_iter().find(|edit| edit.id == id));
        match left {
            Some(left) => {
                left.draft.update(cx, |draft, _| {
                    if let Kind::Remote { save: own, .. } = &mut draft.kind {
                        *own = Some(save);
                    }
                });
                // Those who show the edits left behind hear that this one is not.
                cx.default_global::<Kept>();
                left.draft
            }
            None => cx.new(|_| Draft { kind: Kind::Remote { scope: scope.into(), id: 0, save: Some(save) }, latest: None, turn: Arc::default() }),
        }
    }

    pub fn text(&self) -> Option<&str> {
        self.latest.as_deref()
    }

    /// Keeps `text`, or nothing for None. The first edit goes to the disk at once; what is typed during a write goes in one.
    pub fn write(this: &Entity<Draft>, text: Option<String>, cx: &mut App) -> Task<Result<(), String>> {
        this.update(cx, |draft, _| draft.latest = text.clone());
        if matches!(this.read(cx).kind, Kind::Remote { .. }) {
            match text {
                Some(_) => keep(this, cx),
                None => forget(this, cx),
            }
            return Task::ready(Ok(()));
        }
        let own = this.clone();
        drafts::hold(this.entity_id(), move |cx| flush(&own, cx), cx);
        flush(this, cx)
    }

    /// Runs `save`, which writes `text` to the file, once the copy on disk is this very text; false when it is another one
    /// by now. `save` gets the revision of the copy. A copy written meanwhile waits, or it would look like another editor's.
    pub fn commit(this: &Entity<Draft>, text: String, save: impl FnOnce(Option<String>, &mut App) -> Task<Result<(), String>> + 'static, cx: &mut App) -> Task<Result<bool, String>> {
        let this = this.clone();
        cx.spawn(async move |cx| {
            let turn = this.read_with(cx, |draft, _| draft.turn.clone());
            let _turn = turn.lock().await;
            let ready = this.read_with(cx, |draft, _| {
                let latest = draft.latest.as_deref() == Some(&text);
                match &draft.kind {
                    Kind::Local { revision, stored, .. } => (latest && stored.as_deref() == Some(&text) && revision.is_some()).then(|| revision.clone()),
                    Kind::Remote { .. } => latest.then_some(None),
                }
            });
            let Some(revision) = ready else { return Ok(false) };
            cx.update(|cx| save(revision, cx)).await?;
            Ok(true)
        })
    }

    /// Its editor is gone. An edit that is not saved waits for a person then.
    pub fn detach(this: &Entity<Draft>, cx: &mut App) {
        if this.read(cx).latest.is_none() || !matches!(this.read(cx).kind, Kind::Remote { .. }) {
            return;
        }
        let kept = cx.default_global::<Kept>();
        kept.last += 1;
        let next = kept.last;
        this.update(cx, |draft, _| {
            if let Kind::Remote { id, save, .. } = &mut draft.kind {
                (*id, *save) = (next, None);
            }
        });
    }
}

/// Writes the copy to the disk until it is the latest text.
fn flush(this: &Entity<Draft>, cx: &mut App) -> Task<Result<(), String>> {
    let this = this.clone();
    cx.spawn(async move |cx| {
        let turn = this.read_with(cx, |draft, _| draft.turn.clone());
        let _turn = turn.lock().await;
        loop {
            let next = this.read_with(cx, |draft, _| match &draft.kind {
                Kind::Local { session, path, revision, stored } if *stored != draft.latest => Some((session.clone(), path.clone(), revision.clone(), draft.latest.clone())),
                _ => None,
            });
            let Some((session, path, revision, text)) = next else { break };
            let next = store(session, path, revision, text.clone(), cx).await?;
            this.update(cx, |draft, _| {
                if let Kind::Local { revision, stored, .. } = &mut draft.kind {
                    (*revision, *stored) = (next, text);
                }
            });
        }
        cx.update(|cx| drafts::release(this.entity_id(), cx));
        Ok(())
    })
}

/// Saves a copy over the one of `expected`, or removes that one.
async fn store(session: String, path: String, expected: Option<String>, text: Option<String>, cx: &mut AsyncApp) -> Result<Option<String>, String> {
    let removes = text.is_none();
    #[cfg(feature = "driver")]
    if removes {
        crate::e2e::REMOVAL.waits(cx).await;
    }
    let (id, file, of) = (session.clone(), path.clone(), expected.clone());
    let saving = cx.update(|cx| host::call(move |app| async move { save_editor_draft(app.state(), id, file, of, text).await }, cx));
    let error = match saving.await {
        Ok(revision) => return Ok(revision),
        Err(error) => error,
    };
    if !removes {
        return Err(error);
    }
    // Only our own copy is ours to remove. Another window's stays, and this editor has nothing to wait for any more.
    let now = cx.update(|cx| host::call(move |app| async move { read_editor_draft(app.state(), session, path).await }, cx)).await?;
    if now.map(|draft| draft.revision) == expected { Err(error) } else { Ok(None) }
}

fn keep(this: &Entity<Draft>, cx: &mut App) {
    if cx.default_global::<Kept>().edits.contains(this) {
        return;
    }
    cx.default_global::<Kept>().edits.push(this.clone());
    let own = this.clone();
    let flush = move |cx: &mut App| {
        let own = own.clone();
        let save = match &own.read(cx).kind {
            Kind::Remote { save: Some(save), .. } => Some(save.clone()),
            _ => None,
        };
        let saving = save.map(|save| save(cx));
        cx.spawn(async move |cx| {
            if let Some(saving) = saving {
                saving.await;
            }
            if cx.update(|cx| cx.default_global::<Kept>().edits.contains(&own)) { Err(LEFT.to_string()) } else { Ok(()) }
        })
    };
    drafts::hold(this.entity_id(), flush, cx);
}

fn forget(this: &Entity<Draft>, cx: &mut App) {
    cx.default_global::<Kept>().edits.retain(|edit| edit != this);
    drafts::release(this.entity_id(), cx);
}

/// An edit whose editor is gone.
#[derive(Clone, PartialEq)]
pub struct Left {
    pub id: u64,
    draft: Entity<Draft>,
}

impl Left {
    /// Its text, None once an editor has it again or it was dropped.
    pub fn reveal(&self, cx: &App) -> Option<String> {
        self.is_left(cx).then(|| self.draft.read(cx).latest.clone())?
    }

    pub fn discard(&self, cx: &mut App) {
        if self.is_left(cx) {
            self.draft.update(cx, |draft, _| draft.latest = None);
            forget(&self.draft, cx);
        }
    }

    fn is_left(&self, cx: &App) -> bool {
        cx.try_global::<Kept>().is_some_and(|kept| kept.edits.contains(&self.draft)) && matches!(&self.draft.read(cx).kind, Kind::Remote { id, save: None, .. } if *id == self.id)
    }
}

/// The edits left behind, of one file for a `scope`.
pub fn waiting(scope: Option<&str>, cx: &App) -> Vec<Left> {
    let edits = cx.try_global::<Kept>().map(|kept| kept.edits.as_slice()).unwrap_or_default();
    let left = |draft: &Entity<Draft>| match &draft.read(cx).kind {
        Kind::Remote { scope: own, id, save: None } if scope.is_none_or(|scope| scope == own) => Some(Left { id: *id, draft: draft.clone() }),
        _ => None,
    };
    edits.iter().filter_map(left).collect()
}

/// Draws the view again when an edit is left behind or taken up.
pub fn watch<V: 'static>(cx: &mut gpui_kit::Context<V>) -> gpui_kit::Subscription {
    cx.observe_global::<Kept>(|_, cx| cx.notify())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::TestAppContext;

    use super::*;

    fn done<T: 'static>(task: Task<T>, cx: &mut TestAppContext) -> Option<T> {
        let answer = Rc::new(RefCell::new(None));
        let told = answer.clone();
        cx.update(|cx| cx.spawn(async move |_| *told.borrow_mut() = Some(task.await)).detach());
        cx.run_until_parked();
        answer.take()
    }

    #[gpui_kit::test]
    fn an_edit_of_another_computers_file_waits_in_memory_and_holds_the_quit(cx: &mut TestAppContext) {
        let draft = cx.update(|cx| Draft::remote("a", None, |_| Task::ready(()), cx));
        cx.update(|cx| Draft::write(&draft, Some("mine".into()), cx)).detach();
        // The editor still has it.
        assert!(cx.update(|cx| waiting(None, cx).is_empty()));
        let quit = cx.update(drafts::flush);
        assert_eq!(done(quit, cx), Some(Err(LEFT.to_string())));
        cx.update(|cx| Draft::detach(&draft, cx));
        let left = cx.update(|cx| waiting(Some("a"), cx)).remove(0);
        assert_eq!(cx.update(|cx| (left.reveal(cx), waiting(Some("b"), cx).len())), (Some("mine".into()), 0));
        let again = cx.update(|cx| Draft::remote("a", Some(left.id), |_| Task::ready(()), cx));
        assert_eq!(again.read_with(cx, |draft, _| draft.text().map(String::from)).as_deref(), Some("mine"));
        // An editor has it again: an old dialog cannot read or drop it.
        cx.update(|cx| left.discard(cx));
        assert_eq!((cx.update(|cx| left.reveal(cx)), again.read_with(cx, |draft, _| draft.text().is_some())), (None, true));
        cx.update(|cx| Draft::write(&again, None, cx)).detach();
        let quit = cx.update(drafts::flush);
        assert_eq!(done(quit, cx), Some(Ok(())));
    }

    #[gpui_kit::test]
    fn only_the_latest_text_is_committed(cx: &mut TestAppContext) {
        let draft = cx.update(|cx| Draft::remote("a", None, |_| Task::ready(()), cx));
        cx.update(|cx| Draft::write(&draft, Some("new".into()), cx)).detach();
        let commit = |text: &str, cx: &mut TestAppContext| {
            let text = text.to_string();
            cx.update(|cx| Draft::commit(&draft, text, |_, _| Task::ready(Ok(())), cx))
        };
        let (old, new) = (commit("old", cx), commit("new", cx));
        assert_eq!((done(old, cx), done(new, cx)), (Some(Ok(false)), Some(Ok(true))));
    }
}
