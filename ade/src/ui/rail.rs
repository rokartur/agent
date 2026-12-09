//! The app rail: one icon per page, top to bottom in the order the user dragged them to. It lists only the pages that
//! exist; the usage page joins it with its milestone.

use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Selectable as _, v_flex};
use gpui_kit::*;

use crate::ui::arc::{self, Variant};

pub struct Page {
    /// Stored in `settings.json`'s `rail`.
    pub id: &'static str,
    pub icon: IconName,
    pub name: &'static str,
}

pub const SESSIONS: &str = "sessions";
pub const PROJECTS: &str = "projects";
pub const ACTIVITY: &str = "activity";
pub const SETTINGS: &str = "settings";

pub const PAGES: &[Page] = &[
    Page { id: SESSIONS, icon: IconName::Bot, name: "Sessions" },
    Page { id: PROJECTS, icon: IconName::LayoutDashboard, name: "Projects" },
    Page { id: ACTIVITY, icon: IconName::Inbox, name: "Activity" },
    Page { id: SETTINGS, icon: IconName::Settings, name: "Settings" },
];

/// The pages in rail order: those `saved` names, in its order, then the rest in their default order.
pub fn order(saved: &[String]) -> Vec<&'static Page> {
    let mut pages: Vec<&Page> = saved.iter().filter_map(|id| PAGES.iter().find(|page| page.id == *id)).collect();
    for page in PAGES {
        if !pages.iter().any(|placed| placed.id == page.id) {
            pages.push(page);
        }
    }
    pages
}

/// The rail order with `moved` put in `target`'s place.
pub fn move_to(saved: &[String], moved: &str, target: &str) -> Vec<String> {
    let mut ids: Vec<String> = order(saved).iter().map(|page| page.id.to_string()).collect();
    let (Some(from), Some(to)) = (ids.iter().position(|id| id == moved), ids.iter().position(|id| id == target)) else { return ids };
    let id = ids.remove(from);
    ids.insert(to, id);
    ids
}

#[derive(Clone)]
struct Dragged(&'static Page);

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Dragged>) -> impl IntoElement {
        let theme = cx.theme();
        div().p_1().rounded(theme.radius).border_1().border_color(theme.border).bg(theme.popover).shadow_md().child(Icon::new(self.0.icon.clone()).size_4())
    }
}

/// `current` is the shown page's id. `open` shows a page, `reorder` saves a new order, `hide` hides the rail.
pub fn rail(
    saved: Vec<String>,
    current: &'static str,
    open: impl Fn(&'static str, &mut Window, &mut App) + 'static,
    reorder: impl Fn(Vec<String>, &mut App) + 'static,
    hide: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let (open, reorder, hide) = (Rc::new(open), Rc::new(reorder), Rc::new(hide));
    let mut column = v_flex().id("rail").test_support().flex_none().w(px(40.)).h_full().items_center().gap_1().pt_1();
    for page in order(&saved) {
        let open = open.clone();
        let (reorder, saved) = (reorder.clone(), saved.clone());
        let button = arc::icon_button(SharedString::from(format!("rail-{}", page.id)), Variant::Ghost, page.icon.clone(), page.name)
            .selected(page.id == current)
            .on_click(move |_, window, cx| open(page.id, window, cx));
        column = column.child(
            div()
                .id(SharedString::from(format!("rail-slot-{}", page.id)))
                .test_support()
                .rounded(px(6.))
                .child(button)
                .on_drag(Dragged(page), |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                .drag_over::<Dragged>(|style, _, _, cx| style.bg(cx.theme().sidebar_accent))
                .on_drop(move |dragged: &Dragged, _, cx| reorder(move_to(&saved, dragged.0.id, page.id), cx)),
        );
    }
    column.context_menu(move |menu, _, _| {
        let hide = hide.clone();
        menu.item(PopupMenuItem::new("Hide rail").on_click(move |_, _, cx| hide(cx)))
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_saved_order_comes_first_and_a_drop_takes_the_targets_place() {
        let ids = |saved: &[String]| super::order(saved).iter().map(|page| page.id).collect::<Vec<_>>();
        assert_eq!(ids(&[]), ["sessions", "projects", "activity", "settings"]);
        assert_eq!(ids(&["projects".into(), "gone".into()]), ["projects", "sessions", "activity", "settings"], "an unknown id is dropped");
        assert_eq!(super::move_to(&[], "projects", "sessions"), ["projects", "sessions", "activity", "settings"]);
        assert_eq!(super::move_to(&["projects".into()], "projects", "sessions"), ["sessions", "projects", "activity", "settings"]);
    }
}
