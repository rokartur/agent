//! The welcome page in a window, over answers the host would give.

use std::rc::Rc;
use std::time::Duration;

use ade_host::onboarding::ProjectScan;
use gpui_kit::base::{Root, TestSupportExt as _};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, ElementId, Modifiers, SharedString, TestAppContext, VisualTestContext, point, size};

use super::model::tests::{DAY, NOW, candidate};
use super::projects::Projects;
use super::*;
use crate::look::{self, Choice};
use crate::query::Held;
use crate::ui::kit::part;

/// The host's calls run on threads of their own, which the test's clock does not know.
pub fn until(cx: &mut TestAppContext, what: impl Fn(&App) -> bool) {
    cx.executor().allow_parking();
    for _ in 0..500 {
        cx.run_until_parked();
        if cx.update(|cx| what(cx)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    panic!("it never came");
}

pub fn open<V: Render>(cx: &mut TestAppContext, build: impl FnOnce(&mut Window, &mut Context<V>) -> V) -> (AnyWindowHandle, Entity<V>) {
    cx.update(crate::ui::kit::install);
    let mut shown = None;
    let window = cx.open_window(size(px(800.), px(900.)), |window, cx| {
        look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
        let view = cx.new(|cx| build(window, cx));
        shown = Some(view.clone());
        Root::new(view, window, cx)
    });
    (window.into(), shown.expect("the window drew its view"))
}

/// The list of four projects: two checkouts of one repository, another repository, and a folder outside Git.
fn scan() -> ProjectScan {
    let in_repository = |path: &str, repository: &str, days: u64| {
        let mut found = candidate(path);
        let git = found.git.as_mut().unwrap();
        (git.remote_key, git.repository) = (Some(format!("github.com/{repository}")), Some(repository.into()));
        found.last_active_at = NOW - days * DAY;
        found
    };
    let mut notes = candidate("/w/notes");
    notes.git = None;
    ProjectScan { candidates: vec![in_repository("/w/app", "example/app", 2), in_repository("/w/app-review", "example/app", 3), in_repository("/w/lib", "example/lib", 1), notes], truncated: false }
}

fn checked(window: &Window, id: impl Into<ElementId>) -> Option<bool> {
    window.find(id).checked()
}

#[gpui_kit::test]
fn found_projects_are_listed_by_repository_and_picked(cx: &mut TestAppContext) {
    crate::host::tests::host(cx, |_| {});
    // Held here first, the view shares these answers instead of asking the host.
    let (found, _projects): (Held<ProjectScan>, _) =
        cx.update(|cx| (query::query("onboarding-scan/codex", |_| async { Ok(scan()) }, cx), query::blocking(data::PROJECTS, |_| Ok(Vec::<ade_host::projects::ProjectEntry>::new()), cx)));
    let (window, projects) = open(cx, |_, cx| {
        let mut projects = Projects::new(None, true, cx);
        projects.read(vec!["codex"], cx);
        projects
    });
    until(cx, |cx| found.data(cx).is_some());
    let on_box = cx
        .update_window(window, |_, window, cx| {
            projects.update(cx, |projects, cx| projects.select(["/w/app".to_string(), "/w/lib".to_string()].into(), false, cx));
            window.render_frame(cx);
            let of = |key: &'static str, name: &'static str| part(&ElementId::from(SharedString::from(key)), name);
            // Newest first, a repository with several checkouts open, folders outside Git folded.
            assert!(window.find(of("remote:github.com/example/app", "all")).bounds().top() > window.within("/w/lib").find("pick").bounds().top());
            assert_eq!(window.within("/w/lib").find("pick").checked(), Some(true));
            assert_eq!(window.within("/w/app").find("pick").checked(), Some(true));
            assert_eq!(window.within("/w/app-review").find("pick").checked(), Some(false));
            assert_eq!(window.find_all("pick").len(), 3);
            assert_eq!(projects.read(cx).picked(cx), (2, 2));

            // The box and its row each turn a project once.
            window.within("/w/app-review").click("pick", cx);
            assert_eq!(projects.read(cx).picked(cx).0, 3);
            window.within("/w/app-review").find("pick").bounds().center()
        })
        .unwrap();
    VisualTestContext::from_window(window, cx).simulate_click(point(on_box.x + px(80.), on_box.y), Modifiers::default());
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(projects.read(cx).picked(cx).0, 2);
        window.click("select-none", cx);
        assert_eq!(projects.read(cx).picked(cx).0, 0);
        assert_eq!(checked(window, "import"), Some(false));
        window.click("select-all", cx);
        assert_eq!(projects.read(cx).picked(cx).0, 4);
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_welcome_state_that_cannot_be_read_locks_nobody_out(cx: &mut TestAppContext) {
    crate::host::tests::host(cx, |_| {});
    let state: Held<OnboardingState> = cx.update(|cx| query::query(ONBOARDING, |_| async { Err("no disk".into()) }, cx));
    until(cx, |cx| state.error(cx).is_some());
    let retried = Rc::new(std::cell::Cell::new(false));
    struct Page(SharedString, Rc<std::cell::Cell<bool>>);
    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Page>) -> impl IntoElement {
            let retried = self.1.clone();
            page::unread(self.0.clone(), move |_, _, _| retried.set(true), |_, _, _| {}, cx)
        }
    }
    let error = cx.update(|cx| state.error(cx).unwrap().clone());
    let (window, _) = open(cx, |_, _| Page(error, retried.clone()));
    cx.update_window(window, |_, window, cx| window.click("retry", cx)).unwrap();
    assert!(retried.get());
}
