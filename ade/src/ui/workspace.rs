//! The workspace pickers above the composer: where the next session works (a new worktree, an existing one, the
//! repository's own checkout) and, for a new worktree, the ref it starts from. Also the worktree creation that
//! follows a pick, and the dialog that asks before a project script runs the first time.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::searchable_list::{SearchableListDelegate, SearchableListItem, SearchableVec};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{ActiveTheme as _, IndexPath, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::event::Event;
use crate::session::Session;
use crate::store::Layers;
use crate::store::SessionMeta;
use crate::ui::arc::{self, Variant};
use crate::workspace::{self, Ask, Creation, Progress, ProjectFile, Script, WorkspaceMode};

const NEW_WORKTREE: &str = "New worktree";
const CURRENT_CHECKOUT: &str = "Current checkout";

pub struct WorkspacePickers {
    /// The project directory the pickers were read for.
    pub project: String,
    /// None outside a git repository, where every session works in its directory, and until the background read ends.
    repo: Option<PathBuf>,
    mode: Entity<SelectState<SearchableVec<String>>>,
    start_from: Entity<SelectState<StartFrom>>,
    /// Closes once the background read has ended, whether or not it found a repository.
    loading: async_channel::Receiver<()>,
    _mode_changed: Subscription,
}

/// What the pickers offer for one repository, read off the UI thread so git stays out of the start time.
struct Choices {
    repo: PathBuf,
    worktrees: Vec<String>,
    starts: Vec<String>,
    start: String,
}

impl WorkspacePickers {
    /// The pickers for the project at `cwd`, whose settings layers are `layers`.
    pub fn new(cwd: &str, layers: Layers, window: &mut Window, cx: &mut Context<WorkspacePickers>) -> WorkspacePickers {
        let mode = cx.new(|cx| SelectState::new(SearchableVec::new(modes(Vec::new())), Some(IndexPath::default()), window, cx));
        let start_from = cx.new(|cx| SelectState::new(StartFrom::new(Vec::new()), None, window, cx).searchable(true));
        let mode_changed = cx.observe(&mode, |_, _, cx| cx.notify());
        let project = cwd.to_string();
        let cwd = PathBuf::from(cwd);
        let read = cx.background_spawn(async move { choices(&cwd, &layers) });
        let (loaded, loading) = async_channel::bounded::<()>(1);
        cx.spawn_in(window, async move |this, cx| {
            let _loaded = loaded;
            let Some(choices) = read.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                this.mode.update(cx, |mode, cx| mode.set_items(SearchableVec::new(modes(choices.worktrees)), window, cx));
                this.start_from.update(cx, |start_from, cx| {
                    start_from.set_items(StartFrom::new(choices.starts), window, cx);
                    start_from.set_selected_value(&choices.start, window, cx);
                });
                this.repo = Some(choices.repo);
                cx.notify();
            });
        })
        .detach();
        WorkspacePickers { project, repo: None, mode, start_from, loading, _mode_changed: mode_changed }
    }

    /// The focus of the workspace-mode picker, or with `branch` of the start-from one, which shows only for a new worktree.
    pub fn picker(&self, branch: bool, cx: &App) -> FocusHandle {
        if branch { self.start_from.focus_handle(cx) } else { self.mode.focus_handle(cx) }
    }

    pub fn in_repo(&self) -> bool {
        self.repo.is_some()
    }

    /// Sets the workspace-mode picker to a new worktree.
    pub fn choose_new_worktree(&self, window: &mut Window, cx: &mut App) {
        self.mode.update(cx, |mode, cx| mode.set_selected_value(&NEW_WORKTREE.to_string(), window, cx));
    }

    /// Closes once the pickers know whether the project is a repository; None when they already do.
    pub fn loading(&self) -> Option<async_channel::Receiver<()>> {
        (!self.loading.is_closed()).then(|| self.loading.clone())
    }

    fn choice(&self, cx: &App) -> WorkspaceMode {
        if self.repo.is_none() {
            return WorkspaceMode::Current;
        }
        match self.mode.read(cx).selected_value().map(String::as_str) {
            Some(NEW_WORKTREE) | None => WorkspaceMode::NewWorktree { start_from: self.start_from.read(cx).selected_value().cloned().unwrap_or_else(|| "HEAD".into()) },
            Some(CURRENT_CHECKOUT) => WorkspaceMode::Current,
            Some(path) => WorkspaceMode::Existing(PathBuf::from(path)),
        }
    }

    /// Points `meta` at the directory the choice names. For a new worktree it returns what `create_for` creates once
    /// the session is open.
    pub fn place(&self, meta: &mut SessionMeta, store_root: &Path, cx: &App) -> Option<Creation> {
        // shortcut: a session of another project than the shown one starts in its folder and moves on its first prompt
        // once shown; upgrade with pickers per project.
        if meta.cwd != self.project {
            return None;
        }
        let repo = self.repo.clone()?;
        meta.project = std::mem::take(&mut meta.cwd);
        match self.choice(cx) {
            // The project's own folder, which may sit below the repo's root.
            WorkspaceMode::Current => {
                meta.cwd = meta.project.clone();
                None
            }
            WorkspaceMode::Existing(path) => {
                meta.cwd = path.to_string_lossy().into_owned();
                None
            }
            WorkspaceMode::NewWorktree { start_from } => {
                let path = workspace::worktree_path(store_root, &repo, &meta.id);
                meta.cwd = path.to_string_lossy().into_owned();
                Some(Creation { repo, path, name: meta.id.clone(), start_from })
            }
        }
    }
}

fn modes(worktrees: Vec<String>) -> Vec<String> {
    let mut modes = vec![NEW_WORKTREE.to_string(), CURRENT_CHECKOUT.to_string()];
    modes.extend(worktrees);
    modes
}

/// None outside a git repository. The default start point is `worktree.startFrom` of `agent.json`, listed even when
/// no ref has that name yet, else the branch the main checkout has out.
fn choices(cwd: &Path, layers: &Layers) -> Option<Choices> {
    let repo = workspace::repo_of(cwd).ok()?;
    let worktrees = workspace::worktrees(&repo).unwrap_or_default().iter().map(|path| path.to_string_lossy().into_owned()).collect();
    let mut starts = workspace::start_points(&repo).unwrap_or_default();
    let configured = ProjectFile::read(&repo, layers).ok().and_then(|project| project.worktree.start_from);
    let start = configured.or_else(|| workspace::git(&repo, &["branch", "--show-current"]).ok()).unwrap_or_default();
    if !start.is_empty() && !starts.contains(&start) {
        starts.insert(0, start.clone());
    }
    Some(Choices { repo, worktrees, starts, start })
}

/// The start-from choices, led by the typed text when it reads as a commit id no ref is named.
struct StartFrom {
    refs: Vec<String>,
    matched: Vec<String>,
}

impl StartFrom {
    fn new(refs: Vec<String>) -> StartFrom {
        StartFrom { matched: refs.clone(), refs }
    }
}

impl SearchableListDelegate for StartFrom {
    type Item = String;

    fn items_count(&self, _: usize) -> usize {
        self.matched.len()
    }

    fn item(&self, ix: IndexPath) -> Option<&String> {
        self.matched.get(ix.row)
    }

    fn position<V>(&self, value: &V) -> Option<IndexPath>
    where
        String: SearchableListItem<Value = V>,
        V: PartialEq,
    {
        self.matched.iter().position(|item| item.value() == value).map(|row| IndexPath::default().row(row))
    }

    fn perform_search(&mut self, query: &str, _: &mut Window, _: &mut App) -> Task<()> {
        self.matched = self.refs.iter().filter(|item| item.matches(query)).cloned().collect();
        let query = query.trim();
        let commit = (4..=40).contains(&query.len()) && query.bytes().all(|byte| byte.is_ascii_hexdigit());
        if commit && !self.refs.iter().any(|item| item == query) {
            self.matched.insert(0, query.to_string());
        }
        Task::ready(())
    }
}

/// Mechanic 21: the session holds its agent, and so its first prompt, until its worktree is created; each step shows
/// in its thread as it happens. A setup script the user has not approved in this exact text is shown first.
pub fn create_for(session: &Entity<Session>, creation: Creation, root: PathBuf, window: &mut Window, cx: &mut App) {
    let (release, gate) = async_channel::bounded::<()>(1);
    let layers = session.update(cx, |session, cx| {
        session.hold_until(gate);
        session.warm(cx);
        session.layers()
    });
    let session = session.downgrade();
    let (repo, ask_root, ask_layers) = (creation.repo.clone(), root.clone(), layers.clone());
    let ask = cx.background_spawn(async move { workspace::to_ask(&ask_root, &repo, &ask_layers, Script::Setup) });
    window
        .spawn(cx, async move |cx| {
            // An error here (a broken agent.json) comes back from `create`, which reads the same files.
            let ask = ask.await.ok().flatten();
            let _ = cx.update(|window, cx| match ask {
                Some(ask) => ask_to_run(ask, "in each new worktree", false, window, cx, move |consent, _, cx| create_worktree(session, creation, root, layers, consent, release, cx)),
                None => create_worktree(session, creation, root, layers, None, release, cx),
            });
        })
        .detach();
}

/// Creates the worktree in the background, shows each step in the thread, and opens the gate when it ends.
fn create_worktree(session: WeakEntity<Session>, creation: Creation, root: PathBuf, layers: Layers, consent: Option<String>, release: async_channel::Sender<()>, cx: &mut App) {
    let steps = workspace::create_in_background(creation, root, layers, consent);
    cx.spawn(async move |cx| {
        while let Ok(progress) = steps.recv().await {
            let (event, failed) = match progress {
                Progress::Output(line) => {
                    if session.update(cx, |session, cx| session.push_setup_output(line, cx)).is_err() {
                        break;
                    }
                    continue;
                }
                Progress::Step(text) => (Event::Notice { text }, false),
                Progress::SetupFailed(text) => (Event::Error { text }, false),
                Progress::Done(Ok(worktree)) => (Event::Notice { text: format!("Worktree ready on {}", worktree.branch) }, false),
                Progress::Done(Err(text)) => (Event::Error { text }, true),
            };
            let pushed = session.update(cx, |session, cx| {
                // Before the gate opens: the session's directory may be missing or another session's.
                if failed {
                    session.refuse_agent("The worktree was not created, so the agent does not start.".into());
                }
                session.push(vec![event], cx);
            });
            if pushed.is_err() {
                break;
            }
        }
        // A failed script's last lines are in its error row.
        let _ = session.update(cx, |session, cx| session.clear_setup_output(cx));
        drop(release);
    })
    .detach();
}

/// Asks before `ask` runs the first time in this text. Run approves it, Skip goes on without it; `then` hears the text
/// the user approved, if any. With `cancellable`, Cancel and Escape stop the action and `then` never runs; without,
/// Escape is Skip.
pub fn ask_to_run(ask: Ask, purpose: &'static str, cancellable: bool, window: &mut Window, cx: &mut App, then: impl FnOnce(Option<String>, &mut Window, &mut App) + 'static) {
    let then = RefCell::new(Some(then));
    let decide = Rc::new(move |consent: Option<String>, window: &mut Window, cx: &mut App| {
        if let Some(then) = then.borrow_mut().take() {
            then(consent, window, cx);
        }
    });
    let lines = ask.script.lines().count().max(1);
    let script = SharedString::from(shown(&ask.script));
    // Run approves the text itself: the shown one escapes ESC and CR, so it would never match the script.
    let raw = SharedString::from(ask.script.clone());
    let intro = format!("{} asks to run this {purpose}, {lines} line(s). An approval covers this text, not the files it runs.", ask.file);
    window.open_alert_dialog(cx, move |alert, _, cx| {
        let mono = cx.theme().mono_font_family.clone();
        let choose = |id: &'static str, label: &'static str, consent: Option<SharedString>| {
            let decide = decide.clone();
            arc::button(id, Variant::Secondary, label).on_click(move |_, window, cx| {
                window.close_dialog(cx);
                decide(consent.as_ref().map(ToString::to_string), window, cx);
            })
        };
        let footer = h_flex()
            .w_full()
            .gap_2()
            .justify_end()
            .when(cancellable, |this| this.child(arc::button("script-cancel", Variant::Ghost, "Cancel").on_click(|_, window, cx| window.close_dialog(cx))))
            .child(choose("script-skip", "Skip", None))
            .child(choose("script-run", "Run", Some(raw.clone())).primary());
        let escape = decide.clone();
        alert
            .title(format!("Run the {} script?", ask.file))
            .description(
                v_flex()
                    .gap_2()
                    .child(intro.clone())
                    .child(div().id("script-text").max_h(px(240.)).overflow_y_scroll().p_2().rounded_md().bg(cx.theme().muted).font_family(mono).text_xs().child(script.clone())),
            )
            .footer(footer)
            .on_cancel(move |_, window, cx| {
                if !cancellable {
                    escape(None, window, cx);
                }
                true
            })
    });
}

/// The script as the dialog shows it: control, zero-width and bidirectional characters as `\u{..}` escapes, so no
/// text hides behind them.
pub fn shown(script: &str) -> String {
    let mut text = String::with_capacity(script.len());
    for character in script.chars() {
        let hidden =
            (character.is_control() && !matches!(character, '\n' | '\t')) || matches!(character, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{061C}' | '\u{FEFF}');
        if hidden {
            text.push_str(&format!("\\u{{{:04x}}}", character as u32));
        } else {
            text.push(character);
        }
    }
    text
}

impl Render for WorkspacePickers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<WorkspacePickers>) -> impl IntoElement {
        let new_worktree = matches!(self.choice(cx), WorkspaceMode::NewWorktree { .. });
        // Lined up with the composer's box: its width and its padding.
        crate::ui::composer::column(h_flex()).mx_auto().gap_1().when(self.repo.is_some(), |this| {
            this.child(div().flex_none().w(px(150.)).child(Select::new(&self.mode).id("picker-workspace").small().appearance(false))).when(new_worktree, |this| {
                this.child(div().flex_none().w(px(200.)).child(Select::new(&self.start_from).id("picker-start-from").small().appearance(false).title_prefix("From: ").placeholder("Start from")))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;
    use std::rc::Rc;

    use gpui_kit::component::WindowExt as _;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, Entity, TestAppContext, px, size};

    use super::{WorkspacePickers, create_for, shown};
    use crate::session::Session;
    use crate::store::Store;
    use crate::workspace::tests::{app_root, repo, wait_for};
    use crate::workspace::{self, Creation, Worktree, approve};

    fn pickers_on(cwd: &str, cx: &mut TestAppContext) -> Entity<WorkspacePickers> {
        let mut pickers = None;
        let cwd = cwd.to_string();
        cx.open_window(size(px(800.), px(200.)), |window, cx| {
            let view = cx.new(|cx| WorkspacePickers::new(&cwd, Default::default(), window, cx));
            pickers = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        let pickers = pickers.unwrap();
        wait_for("the pickers' repository", || {
            cx.run_until_parked();
            pickers.read_with(cx, |pickers, _| pickers.repo.is_some())
        });
        pickers
    }

    #[gpui_kit::test]
    fn the_default_choice_puts_the_next_session_in_a_new_worktree_from_the_current_branch(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pickers");
        let cwd = repo.to_string_lossy().into_owned();
        let pickers = pickers_on(&cwd, cx);
        let root = repo.parent().unwrap().join("store");
        let mut meta = Session::new_meta(&cwd, Vec::new());
        let creation = pickers.read_with(cx, |pickers, cx| pickers.place(&mut meta, &root, cx)).expect("a new worktree");
        assert_eq!(std::path::PathBuf::from(&meta.cwd), root.join("worktrees/repo").join(&meta.id));
        let steps = workspace::create_in_background(creation, root.clone(), Default::default(), None);
        while steps.recv_blocking().is_ok() {}
        let worktree = Worktree::of(Path::new(&meta.cwd)).unwrap();
        assert_eq!(worktree.branch, format!("ade/{}", meta.id));
        assert_eq!(worktree.base, workspace::git(&repo, &["rev-parse", "main"]).unwrap());
    }

    #[gpui_kit::test]
    fn a_typed_commit_id_is_offered_first_and_a_worktree_starts_there(cx: &mut TestAppContext) {
        use gpui_kit::component::searchable_list::SearchableListDelegate as _;
        let repo = repo("ade-s-start-commit");
        let first = workspace::git(&repo, &["rev-list", "--max-parents=0", "HEAD"]).unwrap();
        let short = &first[..7];
        let mut starts = super::StartFrom::new(vec!["main".into()]);
        let window = cx.add_empty_window();
        let mut search = |query: &str| {
            window.update(|window, cx| drop(starts.perform_search(query, window, cx)));
            starts.matched.clone()
        };
        assert_eq!(search(short), [short]);
        assert_eq!(search("mai"), ["main"]);
        assert_eq!(search("zz12"), Vec::<String>::new());

        let path = repo.parent().unwrap().join("from-commit");
        let worktree = workspace::create(&Creation::new(&repo, &path, "c1", short), &app_root(&repo), &Default::default(), None, &mut |_| {}).unwrap();
        assert_eq!(worktree.base, first);
    }

    #[gpui_kit::test]
    fn a_configured_start_point_no_ref_has_yet_is_offered_not_replaced_by_head(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("pickers-start");
        std::fs::write(repo.join("agent.json"), r#"{"worktree": {"startFrom": "origin/main"}}"#).unwrap();
        let pickers = pickers_on(&repo.to_string_lossy(), cx);
        let mut meta = Session::new_meta(&repo.to_string_lossy(), Vec::new());
        let creation = pickers.read_with(cx, |pickers, cx| pickers.place(&mut meta, &repo, cx)).unwrap();
        assert_eq!(creation.start_from, "origin/main");
    }

    #[gpui_kit::test]
    fn current_checkout_puts_the_session_in_the_project_folder_below_the_repo_root(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("ade-m3-pickers-sub");
        let sub = repo.join("app");
        std::fs::create_dir_all(&sub).unwrap();
        let cwd = sub.to_string_lossy().into_owned();
        let pickers = pickers_on(&cwd, cx);
        let window = cx.windows()[0];
        cx.update_window(window, |_, window, cx| pickers.update(cx, |pickers, cx| pickers.mode.update(cx, |mode, cx| mode.set_selected_value(&super::CURRENT_CHECKOUT.to_string(), window, cx))))
            .unwrap();
        let mut meta = Session::new_meta(&cwd, Vec::new());
        assert!(pickers.read_with(cx, |pickers, cx| pickers.place(&mut meta, &repo, cx)).is_none());
        assert_eq!((meta.cwd.as_str(), meta.project()), (cwd.as_str(), cwd.as_str()));
    }

    #[gpui_kit::test]
    fn run_approves_the_script_as_written_not_as_shown(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let consent = Rc::new(RefCell::new(None));
        let heard = consent.clone();
        let window = cx.open_window(size(px(800.), px(600.)), |window, cx| {
            let view = cx.new(|_| Blank);
            gpui_kit::base::Root::new(view, window, cx)
        });
        cx.update_window(window.into(), |_, window, cx| {
            let ask = workspace::Ask { script: "printf '\x1b[1m'\r\necho ok".into(), file: "agent.json" };
            super::ask_to_run(ask, "in each new worktree", false, window, cx, move |seen, _, _| *heard.borrow_mut() = Some(seen));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("script-run", cx);
        })
        .unwrap();
        assert_eq!(consent.borrow().clone(), Some(Some("printf '\x1b[1m'\r\necho ok".to_string())));
    }

    #[gpui_kit::test]
    fn a_failed_setup_script_shows_its_error_and_the_agent_starts_all_the_same(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("ade-m3-setup-fails");
        std::fs::write(repo.join("agent.json"), r#"{"scripts": {"setup": "echo broken; exit 3"}}"#).unwrap();
        approve(&app_root(&repo), &repo, "echo broken; exit 3").unwrap();
        let marker = repo.parent().unwrap().join("agent-started");
        let (session, path) = session_creating(&repo, vec!["sh".into(), "-c".into(), format!("touch {}", marker.display())], false, cx);
        wait_for("the agent's start", || {
            cx.run_until_parked();
            marker.exists()
        });
        assert!(path.exists());
        let errors = session.read_with(cx, |session, _| {
            session.records.iter().filter_map(|record| if let crate::event::Event::Error { text } = &record.event { Some(text.clone()) } else { None }).collect::<Vec<_>>()
        });
        assert!(errors.iter().any(|text| text.contains("exit 3") && text.contains("broken")), "{errors:?}");
        session.update(cx, |session, cx| _ = session.close(cx));
    }

    #[test]
    fn a_shown_script_escapes_what_would_hide_text() {
        assert_eq!(shown("echo ok\u{202E}gnp.exe\n\techo\u{200B}\r"), "echo ok\\u{202e}gnp.exe\n\techo\\u{200b}\\u{000d}");
    }

    /// An ACP agent in `sh` that answers initialize, session/new and one prompt, and adds a line to `prompt.seen` with
    /// whether the setup script had finished when the prompt came. Appends: after the first turn ADE starts the same
    /// command again in the worktree for its side turns (title, branch name), and a `>` there empties the file.
    const FAKE_AGENT: &str = r#"read -r line; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r line; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"fake"}}'
read -r line; if [ -f setup.done ]; then echo after >> prompt.seen; else echo before >> prompt.seen; fi
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
cat > /dev/null
"#;

    struct Blank;

    impl gpui_kit::Render for Blank {
        fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Blank>) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    /// A window on a fresh session for `command`, with `create_for` making its worktree from `repo`; with
    /// `approve_dialog`, Run is clicked in the setup script's dialog.
    fn session_creating(repo: &Path, command: Vec<String>, approve_dialog: bool, cx: &mut TestAppContext) -> (Entity<Session>, std::path::PathBuf) {
        let path = repo.parent().unwrap().join("s1");
        let store = Rc::new(RefCell::new(Store::open(&repo.parent().unwrap().join("store")).unwrap()));
        let meta = Session::new_meta(&path.to_string_lossy(), command);
        let creation = Creation { repo: repo.to_path_buf(), path: path.clone(), name: "s1".into(), start_from: "main".into() };
        let session = Rc::new(RefCell::new(None));
        let slot = session.clone();
        let root = app_root(repo);
        let window = cx.open_window(size(px(800.), px(600.)), move |window, cx| {
            let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            create_for(&session, creation, root, window, cx);
            *slot.borrow_mut() = Some(session.clone());
            let view = cx.new(|_| Blank);
            gpui_kit::base::Root::new(view, window, cx)
        });
        let session = session.borrow_mut().take().unwrap();
        if approve_dialog {
            wait_for("the setup dialog", || {
                cx.run_until_parked();
                cx.update_window(window.into(), |_, window, cx| window.has_active_dialog(cx)).unwrap()
            });
            cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                window.click("script-run", cx);
            })
            .unwrap();
        }
        (session, path)
    }

    #[gpui_kit::test]
    fn the_first_prompt_goes_only_after_the_approved_setup_script_exits(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("held");
        std::fs::write(repo.join("agent.json"), r#"{"scripts": {"setup": "sleep 1 && touch setup.done"}}"#).unwrap();
        let fake = repo.parent().unwrap().join("fake-agent.sh");
        std::fs::write(&fake, FAKE_AGENT).unwrap();
        // Unapproved: the dialog asks, and Run approves the script for the next worktree too.
        let (session, path) = session_creating(&repo, vec!["sh".into(), fake.to_string_lossy().into_owned()], true, cx);
        session.update(cx, |session, cx| session.send("hi".into(), Vec::new(), cx));
        wait_for("the turn", || {
            cx.run_until_parked();
            cx.executor().advance_clock(std::time::Duration::from_millis(16));
            session.read_with(cx, |session, _| !session.working())
        });
        let ended = session.read_with(cx, |session, _| session.records.iter().map(|record| format!("{:?}", record.event)).collect::<Vec<_>>());
        let seen = std::fs::read_to_string(path.join("prompt.seen")).unwrap_or_default();
        assert_eq!(seen.lines().next(), Some("after"), "{seen:?} {ended:#?}");
        assert!(workspace::approved(&app_root(&repo), &repo, "sleep 1 && touch setup.done").unwrap());
        session.update(cx, |session, cx| _ = session.close(cx));
    }

    #[gpui_kit::test]
    fn a_second_session_with_the_same_id_never_runs_in_the_first_ones_worktree(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("same-id");
        let (first, path) = session_creating(&repo, vec!["/nonexistent/agent".into()], false, cx);
        wait_for("the first worktree", || {
            cx.run_until_parked();
            first.read_with(cx, |session, _| !session.setting_up())
        });
        assert!(path.exists());
        let (second, _) = session_creating(&repo, vec!["sh".into(), "-c".into(), "touch ran-here".into()], false, cx);
        wait_for("the second creation", || {
            cx.run_until_parked();
            second.read_with(cx, |session, _| !session.setting_up())
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        assert!(!path.join("ran-here").exists(), "the second session's agent ran in the first one's worktree");
        let errors = second.read_with(cx, |session, _| {
            session.records.iter().filter_map(|record| if let crate::event::Event::Error { text } = &record.event { Some(text.clone()) } else { None }).collect::<Vec<_>>()
        });
        assert!(errors.iter().any(|text| text.contains("already exists")), "{errors:?}");
    }

    #[gpui_kit::test]
    fn a_session_closed_during_its_setup_never_starts_its_agent(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.executor().allow_parking();
        let repo = repo("closed-in-setup");
        std::fs::write(repo.join("agent.json"), r#"{"scripts": {"setup": "sleep 1"}}"#).unwrap();
        approve(&app_root(&repo), &repo, "sleep 1").unwrap();
        let marker = repo.parent().unwrap().join("agent-started");
        let (session, path) = session_creating(&repo, vec!["sh".into(), "-c".into(), format!("touch {}", marker.display())], false, cx);
        cx.run_until_parked();
        session.update(cx, |session, cx| _ = session.close(cx));
        wait_for("the worktree", || {
            cx.run_until_parked();
            session.read_with(cx, |session, _| !session.setting_up())
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        assert!(path.exists());
        assert!(!marker.exists(), "the agent of a closed session started");
    }
}
