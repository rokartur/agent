//! A group conversation (`bots-room.tsx`). The bots named with @ answer, each in a session of its own, and their results
//! come back here.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use ade_core::bots::{Bot, BotState, JobState, Room};
use ade_host::bots::{BotChange, View};
use ade_host::shell::Upload;
use gpui_kit::component::input::{Enter, IndentInline, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Focusable as _, PathPromptOptions, Role, ScrollHandle, SharedString, Subscription, Window, div, px};

use super::figure::Figure;
use super::form::{checks, fieldset};
use super::model::{folder_name, job_label, job_tone, mention_at};
use super::parts::*;
use crate::look::{look, text};
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::input::Input;
use crate::ui::kit::textarea::{Textarea, TextareaState};
use crate::ui::kit::tooltip;
use crate::ui::nav::BotPlace;

const MIB: u64 = 1 << 20;

/// A file to send, named and measured; its bytes are read when the message leaves.
#[derive(Clone, Debug, PartialEq)]
struct File {
    path: PathBuf,
    name: String,
    size: u64,
}

/// A size as the messages about files write it.
fn size_of(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..MIB => format!("{:.1} KB", bytes as f64 / 1024.),
        _ => format!("{:.1} MB", bytes as f64 / MIB as f64),
    }
}

/// Why `file` cannot join `others` in one message.
// shortcut: the composer's `attachments::check` says the same; call it once that area is in.
fn refusal(file: &File, others: &[File]) -> Option<String> {
    let File { name, size, .. } = file;
    if others.len() >= 100 {
        return Some(format!("Only 100 files fit in one message. {name} was left out."));
    }
    if !ade_core::prompt::is_image(name) {
        return (*size > 50 * MIB).then(|| format!("{name} is {}. Files can be up to 50 MB.", size_of(*size)));
    }
    if *size > 10 * MIB {
        return Some(format!("{name} is {}. Images can be up to 10 MB.", size_of(*size)));
    }
    let images: u64 = others.iter().filter(|other| ade_core::prompt::is_image(&other.name)).map(|other| other.size).sum();
    (images + size > 80 * MIB).then(|| format!("{name} would take the images in this message over 80 MB."))
}

/// The members whose name the text at `cursor` begins, and where its `@` stands.
fn mentioned<'a>(text: &str, cursor: usize, members: &[&'a Bot]) -> (usize, Vec<&'a Bot>) {
    let Some((from, query)) = mention_at(text, cursor) else { return (0, Vec::new()) };
    let lower = query.to_lowercase();
    (from, members.iter().copied().filter(|bot| bot.name.to_lowercase().starts_with(&lower) && bot.name != query).take(8).collect())
}

/// What is left of `now` once `sent` left with a message.
fn rest(now: &str, sent: &str) -> String {
    now.strip_prefix(sent).map_or(now, str::trim_start).to_string()
}

/// The name of a conversation and who is in it, while they are changed.
pub(super) struct Edit {
    pub(super) name: Entity<InputState>,
    members: Vec<String>,
    _name: Subscription,
}

pub struct RoomPage {
    ctx: Ctx,
    /// Empty for a new one.
    id: String,
    pub(super) edit: Option<Edit>,
    pub(super) message: Entity<TextareaState>,
    /// Whether the field's hint says the bots are read-only.
    locked: Option<bool>,
    /// The member the arrows chose in the list of names.
    at: usize,
    files: Vec<File>,
    refused: SharedString,
    scroll: ScrollHandle,
    /// How many messages were drawn last, so a new one is scrolled to.
    shown: Option<usize>,
    _message: Subscription,
}

impl RoomPage {
    pub fn new(id: String, window: &mut Window, cx: &mut Context<RoomPage>) -> RoomPage {
        let message = cx.new(|cx| TextareaState::new(window, cx).rows(3).submit_on_enter(true));
        let _message = cx.subscribe_in(&message, window, |page, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { shift: false, .. } => page.send(window, cx),
            InputEvent::Change => {
                page.at = 0;
                cx.notify();
            }
            _ => cx.notify(),
        });
        // The cursor alone moves the list of names too.
        cx.observe(&message, |_, _, cx| cx.notify()).detach();
        let mut page = RoomPage { ctx: Ctx::new(cx), id, edit: None, message, locked: None, at: 0, files: Vec::new(), refused: "".into(), scroll: ScrollHandle::new(), shown: None, _message };
        if page.id.is_empty() {
            page.edit(None, window, cx);
        }
        page
    }

    fn edit(&mut self, room: Option<&Room>, window: &mut Window, cx: &mut Context<Self>) {
        let (name, members) = room.map(|room| (room.name.clone(), room.members.clone())).unwrap_or_default();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name).validate(|text, _| text.encode_utf16().count() <= 60));
        let _name = cx.subscribe_in(&name, window, |page, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => page.save(window, cx),
            _ => cx.notify(),
        });
        self.edit = Some(Edit { name, members, _name });
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.edit else { return };
        let (name, members) = (edit.name.read(cx).value().to_string(), edit.members.clone());
        if name.trim().is_empty() || members.is_empty() || self.ctx.busy(cx) {
            return;
        }
        let (this, window) = (cx.weak_entity(), window.window_handle());
        let change = BotChange::Room { id: self.id.clone(), name, members };
        self.ctx.acts.update(cx, |acts, cx| {
            acts.change(change, "", cx, move |made, cx| {
                let _ = this.update(cx, |page, cx| {
                    // A new one keeps its form until its page is there.
                    if !page.id.is_empty() {
                        (page.edit, page.shown) = (None, None);
                    }
                    cx.notify();
                });
                let _ = window.update(cx, |_, window, cx| go(BotPlace::Room(made), window, cx));
            })
        });
    }

    fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let found = cx
                .background_spawn(async move {
                    let of = |path: PathBuf| {
                        let size = std::fs::metadata(&path).ok()?.len();
                        Some(File { name: path.file_name()?.to_string_lossy().into_owned(), size, path })
                    };
                    paths.into_iter().filter_map(of).collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |page, cx| page.take(found, cx));
        })
        .detach();
    }

    fn take(&mut self, found: Vec<File>, cx: &mut Context<Self>) {
        let mut refused = Vec::new();
        for file in found {
            match refusal(&file, &self.files) {
                Some(why) => refused.push(why),
                None => self.files.push(file),
            }
        }
        self.refused = refused.join(" ").into();
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.message.read(cx).value().to_string();
        let locked = self.ctx.view(cx).is_none_or(|view| view.read_only);
        if text.trim().is_empty() || self.ctx.busy(cx) || locked {
            return;
        }
        let (files, room) = (self.files.clone(), self.id.clone());
        let (this, window, acts) = (cx.weak_entity(), window.window_handle(), self.ctx.acts.clone());
        let post = move |attachments: Vec<String>, sent: Vec<File>, cx: &mut App| {
            acts.update(cx, |acts, cx| {
                acts.change(BotChange::Post { room, text: text.clone(), attachments }, "", cx, move |_, cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |page, cx| {
                            // What was written and attached while it left stays.
                            page.files.retain(|file| !sent.contains(file));
                            page.message.update(cx, |field, cx| {
                                let left = rest(&field.value(), &text);
                                field.set_value(left, window, cx);
                            });
                            cx.notify();
                        });
                    });
                })
            });
        };
        if files.is_empty() {
            return post(Vec::new(), files, cx);
        }
        let sent = files.clone();
        let saved = crate::host::blocking(
            move |app| {
                let keep = |file: File| {
                    let bytes = std::fs::read(&file.path).map_err(|error| format!("{} could not be read. {error}", file.name))?;
                    let upload = Upload::new(bytes).with("name", file.name).with("agent-room", "1");
                    ade_host::ipc::save_attachment(app.state(), app.state(), app.state(), &upload)
                };
                files.into_iter().map(keep).collect::<Result<Vec<String>, String>>()
            },
            cx,
        );
        self.ctx.acts.update(cx, |acts, cx| acts.track("post", "", saved, cx, move |paths, cx| post(paths, sent, cx)));
    }

    /// Writes the name of `bot` where the message names it.
    fn pick(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.message.update(cx, |field, cx| {
            let (text, cursor) = (field.value().to_string(), field.cursor());
            let Some((from, _)) = mention_at(&text, cursor) else { return };
            let end = from + bot.len() + 2;
            field.set_value(format!("{}@{bot} {}", &text[..from], &text[cursor..]), window, cx);
            field.set_selected_range(end..end, cx);
            field.focus_handle(cx).focus(window, cx);
        });
        self.at = 0;
        cx.notify();
    }

    fn form(&mut self, view: &Rc<View>, room: Option<&Room>, cx: &mut Context<Self>) -> AnyElement {
        let Some(edit) = &self.edit else { return div().into_any_element() };
        let title = room.map_or("New group conversation".to_string(), |room| format!("Edit {}", room.name));
        let bots: Vec<AnyElement> = view
            .bots
            .iter()
            .filter(|bot| bot.state != BotState::Archived || edit.members.contains(&bot.id))
            .map(|bot| {
                let id = bot.id.clone();
                let change = cx.processor(move |page: &mut RoomPage, on: bool, _, cx| {
                    let Some(edit) = &mut page.edit else { return };
                    edit.members.retain(|one| *one != id);
                    if on {
                        edit.members.push(id.clone());
                    }
                    cx.notify();
                });
                let member = Checkbox::new(SharedString::from(format!("member-{}", bot.id)), edit.members.contains(&bot.id)).label(bot.name.clone());
                member.when(!bot.role.is_empty(), |member| member.description(bot.role.clone())).on_change(change).into_any_element()
            })
            .collect();
        let ready = !edit.name.read(cx).value().trim().is_empty() && !edit.members.is_empty();
        let none = bots.is_empty();
        let back = room.is_some();
        let fields = fieldset("")
            .child(Input::new(&edit.name, "Name").labelled())
            .child(checks("room-bots", "Bots").children(bots))
            .when(none, |fields| fields.child(quiet("Make a bot first.", cx)));
        let foot = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(cx.listener(move |page, _, window, cx| {
                if back {
                    (page.edit, page.shown) = (None, None);
                    cx.notify();
                } else {
                    go(BotPlace::Inbox, window, cx);
                }
            })))
            .child(
                Button::new("save")
                    .variant(Variant::Primary)
                    .label("Save")
                    .disabled(!ready)
                    .loading(self.ctx.acts.read(cx).busy == "room")
                    .on_click(cx.listener(|page, _, window, cx| page.save(window, cx))),
            );
        page("bots-room", title.clone())
            .child(page_head(title, "You name who should answer with @name.", cx))
            .children(notices(&self.ctx.acts, cx))
            .child(scroll("bots-room-form").child(div().id("room-form").role(Role::Form).flex().flex_col().flex_none().gap(px(20.)).pb(px(32.)).child(fields).child(foot)))
            .into_any_element()
    }

    fn messages(&self, room: &Room, names: &HashMap<&str, &Bot>, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let now = now();
        let mut rows: Vec<AnyElement> = Vec::new();
        for message in &room.messages {
            let id = |part: &str| SharedString::from(format!("message-{}-{part}", message.id));
            let author = if message.author.is_empty() { div().child("You").into_any_element() } else { bot_name(id("author"), names.get(message.author.as_str()).copied(), true, window, cx) };
            let files = message.attachments.iter().enumerate().map(|(at, path)| {
                let file = div().id(id(&format!("file-{at}"))).child(quiet(SharedString::from(folder_name(path).to_string()), cx));
                tooltip::tip(file, path.clone().into())
            });
            let files: Vec<_> = files.collect();
            let row = said(message.author.is_empty(), id("row"), cx)
                .child(text(div(), 500, 14., 20.).flex().items_center().gap(px(8.)).child(author).child(when(message.at, now, cx)))
                .children(written(id("text"), &message.text))
                .children(files);
            rows.push(row.into_any_element());
        }
        div().id("room-messages").role(Role::List).aria_label("Messages").flex().flex_col().flex_none().gap(px(10.)).children(rows)
    }

    /// The bots whose name is being written, over the field.
    fn names(&self, found: &[&Bot], cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = look(cx);
        let (chosen, muted) = (self.at % found.len().max(1), look.surface_muted);
        let rows: Vec<_> = found
            .iter()
            .enumerate()
            .map(|(at, bot)| {
                let name = bot.name.clone();
                div()
                    .id(("mention", at))
                    .role(Role::ListBoxOption)
                    .aria_label(SharedString::from(name.clone()))
                    .aria_selected(at == chosen)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .when(at == chosen, |row| row.bg(muted))
                    // The field keeps the focus.
                    .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |page, _, window, cx| page.pick(&name, window, cx)))
                    .child(Figure::new(bot.avatar, 14.))
                    .child(div().flex_none().child(SharedString::from(bot.name.clone())))
                    .child(quiet(SharedString::from(bot.role.clone()), cx))
            })
            .collect();
        div()
            .id("room-mentions")
            .role(Role::ListBox)
            .aria_label("Bots")
            .occlude()
            .absolute()
            .left_0()
            .bottom(gpui_kit::relative(1.))
            .w_full()
            .max_w(px(352.))
            .p(px(4.))
            .border_1()
            .border_color(look.border)
            .rounded(px(8.))
            .bg(look.surface_raised)
            .children(rows)
    }

    fn compose(&mut self, members: &[&Bot], locked: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let field = self.message.read(cx);
        let words = field.value().to_string();
        let found = mentioned(&words, field.cursor(), members).1;
        if self.locked.replace(locked) != Some(locked) {
            let hint = if locked { "Bots are read-only" } else { "Message, @name to ask a bot" };
            self.message.update(cx, |field, cx| field.set_placeholder(hint, window, cx));
        }
        let (some, count) = (!found.is_empty(), found.len());
        let names = some.then(|| self.names(&found, cx));
        let chosen = found.get(self.at % count.max(1)).map(|bot| bot.name.clone());
        let step = move |page: &mut RoomPage, by: usize, cx: &mut Context<RoomPage>| {
            if some {
                page.at = (page.at + by) % count;
                cx.stop_propagation();
                cx.notify();
            }
        };
        let (with_enter, with_tab) = (chosen.clone(), chosen);
        let files: Vec<_> = self
            .files
            .iter()
            .enumerate()
            .map(|(at, file)| {
                link(("room-file", at), format!("{} ×", file.name), window, cx).aria_label(SharedString::from(format!("Remove {}", file.name))).on_click(cx.listener(move |page, _, _, cx| {
                    page.files.remove(at);
                    cx.notify();
                }))
            })
            .collect();
        let foot = line()
            .child(button("attach", "Attach", Variant::Ghost).on_click(cx.listener(|page, _, window, cx| page.attach(window, cx))))
            .children(files)
            .child(spacer())
            .child(
                button("send", "Send", Variant::Primary)
                    .disabled(words.trim().is_empty() || locked)
                    .loading(self.ctx.acts.read(cx).busy == "post")
                    .on_click(cx.listener(|page, _, window, cx| page.send(window, cx))),
            );
        div()
            .id("room-compose")
            .role(Role::Form)
            .capture_action(cx.listener(move |page, _: &MoveDown, _, cx| step(page, 1, cx)))
            .capture_action(cx.listener(move |page, _: &MoveUp, _, cx| step(page, count.saturating_sub(1), cx)))
            .capture_action(cx.listener(move |page, _: &Enter, window, cx| {
                if let Some(name) = &with_enter {
                    cx.stop_propagation();
                    page.pick(name, window, cx);
                }
            }))
            .capture_action(cx.listener(move |page, _: &IndentInline, window, cx| match &with_tab {
                Some(name) => {
                    cx.stop_propagation();
                    page.pick(name, window, cx);
                }
                // Tab leaves the field, as it does in the web's.
                None => {
                    cx.stop_propagation();
                    window.focus_next(cx);
                }
            }))
            .relative()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(6.))
            .pb(px(16.))
            .child(Textarea::new(&self.message, "Message"))
            .when(!self.refused.is_empty(), |form| form.child(div().id("room-refused").role(Role::Alert).child(self.refused.clone())))
            .child(foot)
            .children(names)
    }

    fn conversation(&mut self, view: &Rc<View>, room: &Room, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let names: HashMap<&str, &Bot> = view.bots.iter().map(|bot| (bot.id.as_str(), bot)).collect();
        let members: Vec<&Bot> = room.members.iter().filter_map(|id| names.get(id.as_str()).copied()).collect();
        if self.shown.replace(room.messages.len()) != Some(room.messages.len()) {
            self.scroll.scroll_to_bottom();
        }
        let messages = self.messages(room, &names, window, cx);
        let mut jobs: Vec<AnyElement> = Vec::new();
        for job in view.jobs.iter().filter(|job| job.room == room.id && !matches!(job.state, JobState::Done | JobState::Cancelled)) {
            let id = |part: &str| SharedString::from(format!("room-job-{}-{part}", job.id));
            let session = job.session.clone();
            let opens = (!session.is_empty()).then(|| button(id("open"), "Open session", Variant::Ghost).on_click(move |_, window, cx| open_session(&session, window, cx)));
            let name = bot_name(id("bot"), names.get(job.bot.as_str()).copied(), false, window, cx);
            jobs.push(line_row(cx).child(name).child(Badge::new(id("state"), job_label(job.state)).small().tone(job_tone(job.state))).child(spacer()).children(opens).into_any_element());
        }
        let compose = self.compose(&members, view.read_only, window, cx);
        let of = room.clone();
        page("bots-room", room.name.clone())
            .child(
                page_head(room.name.clone(), members.iter().map(|bot| bot.name.as_str()).collect::<Vec<_>>().join(", "), cx)
                    .child(button("edit-room", "Edit", Variant::Secondary).on_click(cx.listener(move |page, _, window, cx| page.edit(Some(&of), window, cx)))),
            )
            .children(notices(&self.ctx.acts, cx))
            .child(
                scroll("bots-room-scroll")
                    .track_scroll(&self.scroll)
                    .child(column().when(room.messages.is_empty(), |column| column.child(empty("Write the first message and name a bot with @.", cx))).child(messages).children(jobs)),
            )
            .child(compose)
            .into_any_element()
    }
}

/// `.bots-messages > li`: the user's own stand on a ground.
pub fn said(mine: bool, id: impl Into<gpui_kit::ElementId>, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
    let muted = look(cx).surface_muted;
    div().id(id).role(Role::ListItem).flex().flex_col().flex_none().min_w_0().px(px(12.)).py(px(8.)).rounded(px(10.)).when(mine, |row| row.bg(muted))
}

impl Render for RoomPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.ctx.view(cx) else { return div().into_any_element() };
        let room = view.rooms.iter().find(|room| room.id == self.id);
        if self.edit.is_some() {
            return self.form(&view, room, cx);
        }
        match room {
            Some(room) => self.conversation(&view, room, window, cx),
            None => page("bots-room", "Group conversation").child(empty("This conversation no longer exists.", cx)).into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, size: u64) -> File {
        File { path: name.into(), name: name.into(), size }
    }

    #[test]
    fn files_past_a_limit_are_refused_with_the_reason() {
        assert_eq!(refusal(&file("a.pdf", 50 * MIB), &[]), None);
        assert_eq!(refusal(&file("a.pdf", 51 * MIB), &[]).unwrap(), "a.pdf is 51.0 MB. Files can be up to 50 MB.");
        assert_eq!(refusal(&file("a.png", 11 * MIB), &[]).unwrap(), "a.png is 11.0 MB. Images can be up to 10 MB.");
        let images: Vec<File> = (0..8).map(|at| file(&format!("{at}.png"), 10 * MIB)).collect();
        assert_eq!(refusal(&file("a.png", 1), &images).unwrap(), "a.png would take the images in this message over 80 MB.");
        assert_eq!(refusal(&file("a.pdf", 1), &images), None);
        let many = vec![file("x.txt", 1); 100];
        assert_eq!(refusal(&file("a.pdf", 1), &many).unwrap(), "Only 100 files fit in one message. a.pdf was left out.");
    }

    #[test]
    fn a_name_is_offered_while_it_is_written_and_not_once_it_is_whole() {
        let [ana, anabel, bo] = ["Ana", "Anabel", "Bo"].map(|name| Bot { name: name.into(), ..Bot::default() });
        let members = [&ana, &anabel, &bo];
        let named = |text: &str| mentioned(text, text.len(), &members).1.into_iter().map(|bot| bot.name.clone()).collect::<Vec<_>>();
        assert_eq!(named("hi @a"), ["Ana", "Anabel"]);
        assert_eq!(named("hi @Ana"), ["Anabel"]);
        assert_eq!(named("hi @"), ["Ana", "Anabel", "Bo"]);
        assert!(named("mail@a").is_empty() && named("hi").is_empty());
    }

    #[test]
    fn what_was_written_while_a_message_left_stays() {
        assert_eq!(rest("hello", "hello"), "");
        assert_eq!(rest("hello and more", "hello"), "and more");
        assert_eq!(rest("another", "hello"), "another");
    }
}
