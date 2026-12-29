//! The menus of the window's tabs, the question before a running terminal closes, and the names written in place: the
//! thread's in the title bar and a device's in its tab (`dock.tsx`, `thread-heading.tsx`).

use std::rc::Rc;

use ade_core::layout::Tab;
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FocusHandle, Focusable as _, KeyDownEvent, SharedString, Stateful, Subscription, WeakEntity, Window, div, px};

use super::{Workspace, browser_tab, lane};
use crate::clipboard;
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, radius, text};
use crate::ui::dock::layout::{Group, Region, Zone, tab_key};
use crate::ui::dock::selection::{self, Close};
use crate::ui::dock::view::title;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::context_menu::context_menu;
use crate::ui::kit::dialog::{self, Dialog, Header};
use crate::ui::kit::dropdown_menu::{self, dropdown_menu};
use crate::ui::kit::focus_ring;
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::menu::{Item, Items};
use crate::ui::kit::overlay::Initial;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::{Keys, Tooltip};
use crate::ui::tabs::Ask;
use crate::ui::{browser, data};

/// What is named: the thread in the title bar, or the device's tab.
#[derive(Clone, PartialEq)]
enum Named {
    Thread(String),
    Device,
}

/// The name being written in place.
pub struct Renaming {
    what: Named,
    original: String,
    field: Entity<InputState>,
    _events: Subscription,
}

type Act = fn(&mut Workspace, &Tab, &mut Window, &mut Context<Workspace>);

/// What the menu of a tab holds; its rows are built again in every frame it is open.
#[derive(Clone)]
struct Row {
    label: &'static str,
    disabled: bool,
    act: Rc<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>,
}

impl Workspace {
    fn tab_rows(&self, tab: &Tab, group: &Group, cx: &App) -> Vec<Row> {
        let key = tab_key(tab);
        let place = self.place(tab);
        let mut rows = Vec::new();
        let mut row = |label: &'static str, disabled: bool, act: Act| {
            let tab = tab.clone();
            rows.push(Row { label, disabled, act: Rc::new(move |workspace, window, cx| act(workspace, &tab, window, cx)) });
        };
        match tab {
            Tab::Lane { .. } if place.is_some() => {
                row("Copy session ID", false, |workspace, tab, window, cx| {
                    if let Tab::Lane { session } = tab
                        && !clipboard::copy(session, cx)
                    {
                        workspace.problem("Could not copy the session ID. Check clipboard access and try again.", window, cx);
                    }
                });
                row("Open in main view", false, |workspace, tab, window, cx| {
                    if let Tab::Lane { session } = tab {
                        workspace.show_related(session.clone(), false, window, cx);
                    }
                });
            }
            Tab::Terminal { .. } => row("Copy terminal ID", false, |workspace, tab, window, cx| {
                if let Tab::Terminal { terminal } = tab
                    && !clipboard::copy(terminal, cx)
                {
                    workspace.problem("Could not copy the terminal ID. Check clipboard access and try again.", window, cx);
                }
            }),
            Tab::Files if self.previewed(tab).is_some() => row("Keep open", false, |workspace, _, _, cx| workspace.keep_file(cx)),
            Tab::Device { .. } => row("Rename", false, |workspace, tab, window, cx| workspace.rename_device(tab, window, cx)),
            _ => {}
        }
        if self.previewed(tab).is_some() {
            row("Copy path", false, |workspace, tab, window, cx| {
                if let (Some(path), Some(owner)) = (workspace.previewed(tab), workspace.place(tab)) {
                    let root = owner.remote_cwd.as_deref().unwrap_or(&owner.cwd);
                    if !clipboard::copy(selection::file_path(root, &path), cx) {
                        workspace.problem("Could not copy the path. Check clipboard access and try again.", window, cx);
                    }
                }
            });
        }
        if matches!(tab, Tab::Browser { .. }) {
            row("Duplicate", false, |workspace, tab, window, cx| workspace.duplicate(tab, window, cx));
            let muted = self.browser_view(&key, cx).muted;
            row(if muted { "Unmute tab" } else { "Mute tab" }, false, |workspace, tab, window, cx| {
                let key = tab_key(tab);
                let muted = workspace.browser_view(&key, cx).muted;
                workspace.mute(&key, !muted, window, cx);
            });
        }
        let alone = group.tabs.len() < 2;
        row("Split right", alone, |workspace, tab, _, cx| workspace.edit(|panes| panes.split(&tab_key(tab), Zone::Right), cx));
        row("Split down", alone, |workspace, tab, _, cx| workspace.edit(|panes| panes.split(&tab_key(tab), Zone::Bottom), cx));
        if !matches!(tab, Tab::Chat | Tab::Lane { .. }) || Self::thread_windows(cx) && place.is_some() {
            row("Pop out", false, |workspace, tab, window, cx| workspace.detach(tab.clone(), window, cx));
        }
        let many = selection::selected(group, self.selection.as_ref()).contains(tab);
        for (action, label) in [(Close::One, if many { "Close selected tabs" } else { "Close" }), (Close::Others, "Close others"), (Close::Right, "Close to the right"), (Close::All, "Close all")] {
            let targets = selection::targets(group, tab, self.selection.as_ref(), action);
            if action == Close::One && targets.is_empty() {
                continue;
            }
            let disabled = targets.is_empty();
            rows.push(Row { label, disabled, act: Rc::new(move |workspace, window, cx| workspace.request_close(targets.clone(), window, cx)) });
        }
        rows
    }

    /// The file a tab shows, by its path in the session's folder.
    fn previewed(&self, tab: &Tab) -> Option<String> {
        match tab {
            Tab::File { path, .. } => Some(path.clone()),
            Tab::Files => self.file.as_ref().filter(|(owner, _)| Some(owner) == self.chat_id().as_ref()).map(|(_, file)| file.path.clone()),
            _ => None,
        }
    }

    /// A tab with its context menu.
    pub fn with_tab_menu(&self, tab: Stateful<Div>, group: &Group, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let (this, of, id) = (cx.weak_entity(), group.tabs[index].clone(), group.id);
        let menu = move |items: Items, _: &mut Window, cx: &mut App| {
            let rows = this.read_with(cx, |workspace, cx| workspace.panes.as_ref().and_then(|panes| panes.group(id)).map(|group| workspace.tab_rows(&of, group, cx)));
            items.items(rows.ok().flatten().unwrap_or_default().into_iter().map(|row| {
                let (this, act) = (this.clone(), row.act);
                Item::new(tr(row.label, cx)).disabled(row.disabled).on_select(move |window, cx| {
                    let _ = this.update(cx, |workspace, cx| act(workspace, window, cx));
                })
            }))
        };
        context_menu(tab, menu).into_any_element()
    }

    /// Where a browser tab is and whether it is muted: as it says itself while it is open.
    fn browser_view(&self, key: &str, cx: &App) -> selection::BrowserView {
        let view = selection::browser_view(&self.browsers, key);
        match self.tabs.get(key).and_then(|open| open.status.as_ref()) {
            Some(status) => {
                let status = status.read(cx);
                selection::BrowserView { location: status.location.clone(), muted: status.muted, ..view }
            }
            None => view,
        }
    }

    /// The same page once more beside it, in the same profile.
    fn duplicate(&mut self, tab: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.browser_view(&tab_key(tab), cx);
        let Tab::Browser { profile, .. } = tab else { return };
        let fresh = browser_tab(profile.clone());
        let key = tab_key(&fresh);
        self.selection = None;
        self.edit(|panes| panes.insert_beside(&tab_key(tab), fresh), cx);
        // Silent before its page is there to play.
        self.ask(&key, Ask::Mute(source.muted), window, cx);
        if let Some(url) = source.location {
            self.ask(&key, Ask::Browse { url, remember: false }, window, cx);
        }
        self.focus_tab(&key, cx);
    }

    /// The menu of the plus after the tabs of the right panel.
    pub fn panel_menu(&self, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.chat()?;
        let this = cx.weak_entity();
        let changed = this.clone();
        let menu = dropdown_menu("panel-menu")
            .open(self.panel_menu)
            .on_change(move |open, _, cx| {
                let _ = changed.update(cx, |workspace, cx| {
                    workspace.panel_menu = open;
                    cx.notify();
                });
            })
            .trigger(|trigger| PanelPlus { label: "New panel tab", command: Some("ade::NewPanelTab"), trigger })
            .content(move |mut items, _, cx| {
                let rows = this.read_with(cx, |workspace, cx| workspace.panel_items(cx)).unwrap_or_default();
                for row in rows {
                    let go = row.go;
                    let item = Item::new(tr(row.label, cx)).icon(row.icon).on_select(move |window, cx| go(window, cx));
                    if row.label != "Browser" {
                        items = items.item(item);
                        continue;
                    }
                    let this = this.clone();
                    items = items.beside(item, Item::new(tr("Open browser in a profile", cx)), move |items, _, cx| {
                        items.items(browser::profiles(cx).into_iter().map(|(id, name)| {
                            let this = this.clone();
                            Item::new(name).on_select(move |_, cx| {
                                let tab = browser_tab(Some(id.clone()));
                                let _ = this.update(cx, |workspace, cx| {
                                    let key = tab_key(&tab);
                                    workspace.show_tab(tab, cx);
                                    workspace.focus_tab(&key, cx);
                                });
                            })
                        }))
                    });
                }
                items
            });
        Some(menu.into_any_element())
    }

    pub fn open_panel_menu(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.panel_menu = true;
        cx.notify();
    }

    /// The menu of the plus after the tabs of a lane.
    pub fn lane_menu(&self, shown: Option<&Tab>, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(Tab::Lane { session }) = shown else { return None };
        let this = cx.weak_entity();
        let of = session.clone();
        let menu = dropdown_menu(SharedString::from(format!("lane-menu-{session}"))).trigger(|trigger| PanelPlus { label: "New tab", command: None, trigger }).content(move |items, _, cx| {
            let rows: [(&str, Act); 4] = [
                ("New session", |workspace, tab, window, cx| {
                    if let Tab::Lane { session } = tab
                        && let Some(project) = workspace.session(session).map(|session| super::project_of(Some(session)))
                    {
                        workspace.new_session(data::Start::In { project, command: None }, Some(session.clone()), window, cx);
                    }
                }),
                ("New terminal", |workspace, tab, _, cx| {
                    if let Tab::Lane { session } = tab {
                        workspace.new_terminal(Some(session.clone()), Region::Bottom, cx);
                    }
                }),
                ("Files", |workspace, _, window, cx| workspace.run(&"ade::ShowFiles".into(), window, cx)),
                ("Browser", |workspace, _, window, cx| workspace.run(&"ade::OpenBrowser".into(), window, cx)),
            ];
            let rows = rows.map(|(label, act)| {
                let (this, tab) = (this.clone(), lane(&of));
                Item::new(tr(label, cx)).on_select(move |window, cx| {
                    let _ = this.update(cx, |workspace, cx| act(workspace, &tab, window, cx));
                })
            });
            items.items(rows)
        });
        Some(menu.into_any_element())
    }

    /// Asks before running programs end; the tab has the keyboard again when they stay.
    pub fn ask_to_close(&mut self, tabs: Vec<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        let (this, keep, count) = (cx.weak_entity(), cx.focus_handle(), tabs.len());
        let (first, held) = (tabs[0].clone(), keep.clone());
        let back = this.clone();
        Dialog::new(move |handle: &dialog::Handle, _, cx| {
            let many = count > 1;
            let heading = if many { tr_with("Close {count} tabs?", &[("count", &count.to_string())], cx) } else { tr("Close this terminal?", cx) };
            let says = if many { "Closing these tabs stops their running terminal programs." } else { "Closing the terminal stops its running program." };
            let (stay, leave, this, tabs) = (handle.clone(), handle.clone(), this.clone(), tabs.clone());
            let buttons = dialog::body()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(Button::new("keep").track_focus(&held).variant(Variant::Secondary).child(tr("Keep open", cx)).on_click(move |_, window, cx| stay.close(window, cx)))
                .child(Button::new("close").variant(Variant::Danger).child(tr(if many { "Close tabs" } else { "Close terminal" }, cx)).on_click(move |_, window, cx| {
                    leave.close(window, cx);
                    let _ = this.update(cx, |workspace, cx| workspace.close_tabs(&tabs, window, cx));
                }));
            div().child(Header::new(handle).title(heading).description(tr(says, cx))).child(buttons)
        })
        .w(px(384.))
        .initial_focus(Initial::This(keep))
        .on_close(move |window, cx| {
            // Closed with its tab, the next one in front has asked for the keyboard already.
            let kept = back.read_with(cx, |workspace, cx| workspace.keyboard.is_none().then(|| workspace.chip(&tab_key(&first), cx)));
            if let Ok(Some(chip)) = kept {
                window.defer(cx, move |window, cx| chip.focus(window, cx));
            }
        })
        .open(window, cx);
    }

    fn write_name(&mut self, what: Named, original: String, value: String, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| InputState::new(window, cx).default_value(value));
        field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        let events = cx.subscribe_in(&field, window, |workspace, _, event: &kit::InputEvent, window, cx| match event {
            kit::InputEvent::PressEnter { .. } => workspace.named(true, true, window, cx),
            kit::InputEvent::Blur => {
                // A thread's name is left as it was by a press on a button; one on anything else keeps what is written.
                let thread = matches!(&workspace.renaming, Some(Renaming { what: Named::Thread(_), .. }));
                let on_button = window.focused(cx).is_some_and(|focus| focus.tab_stop) && !window.context_stack().iter().any(|context| context.contains("Input"));
                workspace.named(!(thread && on_button), false, window, cx);
            }
            _ => {}
        });
        self.renaming = Some(Renaming { what, original, field, _events: events });
        cx.notify();
    }

    /// Ends writing the name; Escape leaves the old one.
    fn named(&mut self, keep: bool, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.take() else { return };
        cx.notify();
        let value = renaming.field.read(cx).value().trim().to_string();
        match renaming.what {
            Named::Device => {
                self.focus_tab("device", cx);
                if keep && !value.is_empty() {
                    let name: String = value.chars().take(120).collect();
                    self.edit(
                        |panes| {
                            panes.update("device", |tab| {
                                if let Tab::Device { name: old, .. } = tab {
                                    *old = Some(name.clone());
                                }
                            })
                        },
                        cx,
                    );
                }
            }
            Named::Thread(id) => {
                if focus {
                    let title = self.chip("title", cx);
                    window.defer(cx, move |window, cx| title.focus(window, cx));
                }
                if keep {
                    self.save_title(id, value, renaming.original, window, cx);
                }
            }
        }
    }

    fn save_title(&mut self, id: String, title: String, original: String, window: &mut Window, cx: &mut Context<Self>) {
        if title.is_empty() {
            toast_stack::show(Toast::warning(tr("Thread title cannot be empty", cx)), window, cx);
            return;
        }
        let Some(session) = self.session(&id).cloned().filter(|_| title != original) else { return };
        let written = data::title_session(&session, Some(title.clone()), false, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Err(error) = written.await else { return };
            let _ = this.update_in(cx, |workspace, window, cx| {
                toast_stack::show(Toast::error(tr("Failed to rename thread", cx)).description(error), window, cx);
                // The text stays for another attempt, unless the user has left the thread.
                if workspace.chat_id().as_ref() == Some(&id) && workspace.renaming.is_none() {
                    workspace.write_name(Named::Thread(id), original, title, window, cx);
                }
            });
        })
        .detach();
    }

    /// Writes a new title of the thread in the title bar; one without a title gets it from its first prompt.
    pub fn rename(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.session(id).map(|session| session.title.clone()).filter(|name| !name.is_empty()) else { return };
        self.write_name(Named::Thread(id.into()), name.clone(), name, window, cx);
    }

    fn rename_device(&mut self, tab: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        let name = title(tab, cx).to_string();
        self.write_name(Named::Device, name.clone(), name, window, cx);
    }

    pub fn tab_doubled(&mut self, tab: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        match tab {
            Tab::Device { .. } => self.rename_device(tab, window, cx),
            Tab::Files => self.keep_file(cx),
            _ => {}
        }
    }

    /// Escape leaves the name as it was, before anything else hears the key.
    fn leaves(cx: &mut Context<Self>) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
        let this: WeakEntity<Workspace> = cx.weak_entity();
        move |event, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                let _ = this.update(cx, |workspace, cx| workspace.named(false, true, window, cx));
            }
        }
    }

    pub fn renaming_device(&self, key: &str, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let renaming = self.renaming.as_ref().filter(|renaming| renaming.what == Named::Device && key == "device")?;
        let field = Input::new(&renaming.field, tr("Device tab name", cx)).h(px(28.)).min_h(px(28.)).w(px(160.)).text_size(px(13.));
        Some(div().id("device-name").capture_key_down(Self::leaves(cx)).flex_none().child(field).into_any_element())
    }

    pub(super) fn title_field(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat_id();
        let renaming = self.renaming.as_ref().filter(|renaming| matches!(&renaming.what, Named::Thread(id) if Some(id) == chat.as_ref()))?;
        let focus: FocusHandle = renaming.field.focus_handle(cx);
        let ring = look(cx).ring;
        let focused = focus.is_focused(window);
        let line = if focused { ring } else { fade(ring, 0.5) };
        let inside = kit::Input::new(&renaming.field).appearance(false).bordered(false).focus_bordered(false).aria_label(tr("Thread title", cx)).p_0().h_auto().text_size(px(14.)).line_height(px(20.));
        let field = text(div().id("title-field"), 500, 14., 20.).capture_key_down(Self::leaves(cx)).relative().flex().items_center().flex_1().min_w(px(112.)).h(px(20.)).rounded(radius::SM);
        // Inset, as the web draws it: the ring takes no room.
        let edge = gpui_kit::BoxShadow { color: line, offset: Default::default(), blur_radius: px(0.), spread_radius: px(1.), inset: true };
        Some(field.shadow(vec![edge]).child(inside).when(focused, |field| field.child(focus_ring(radius::SM, 0., 1., cx))).into_any_element())
    }
}

/// The plus that opens the menu of new tabs.
#[derive(IntoElement)]
struct PanelPlus {
    label: &'static str,
    command: Option<&'static str>,
    trigger: crate::ui::kit::overlay::Trigger,
}

impl RenderOnce for PanelPlus {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.trigger.open;
        let button = dropdown_menu::Button::new("plus", tr(self.label, cx), self.trigger).min_h_0().h(px(32.)).mr(px(4.)).border_0().px(px(6.));
        let button = button.when(!open, |button| button.bg(gpui_kit::transparent_black())).child(icon("plus", 16.));
        Tooltip::text(tr(self.label, cx)).keys(self.command.map(|command| Keys::Command(command.into()))).on(div().id("plus-tip").relative().flex_none().child(button))
    }
}
