use super::*;
use crate::serve::{Shown, State};

impl App {
    pub(super) fn add_client(&mut self, mut client: server::Client) {
        client.queue(&cwd_sequence(&self.cwd));
        client.queue(&self.title);
        if self.working.is_some()
            && self.settings.progress_bar
            && let Some(sequence) = notify::progress(true, |name| client.env(name))
        {
            client.queue(&sequence);
        }
        if let Some(status) = &self.status_sent
            && let Some(sequence) = notify::program_status(status, |name| client.env(name))
        {
            client.queue(&sequence);
        }
        if let Some(url) = self.pending_page.take() {
            client.send(json!({"open": url}));
        }
        self.clients.push(client);
        self.invalidate_screens();
    }

    pub(super) fn input(&mut self, id: u64, input: Input) {
        self.typing_client = Some(id);
        match input {
            Input::Key(key) if key.kind != KeyEventKind::Release => {
                // Typing proves focus, also in terminals that never report it.
                self.set_focus(id, true);
                // A drag released outside the window sends no button-up, so a key stops its edge scroll.
                self.edge_drag = None;
                self.key(key);
            }
            Input::Paste(text) => self.paste(&text),
            Input::Resize(width, height) => {
                if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
                    client.size = (width as usize, height as usize);
                }
                self.invalidate_screens();
            }
            // A held scrollbar keeps the mouse past the frame's edge, also over the git sidebar.
            Input::Mouse(mouse) if self.scrollbar_grab.is_some() && matches!(mouse.kind, MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left)) => self.mouse(mouse),
            // A terminal larger than the shared frame reports clicks outside it.
            Input::Mouse(mouse) if usize::from(mouse.column) < self.size.0 && usize::from(mouse.row) < self.size.1 => self.mouse(mouse),
            Input::Mouse(mouse) => {
                self.hover = None;
                self.scrollbar_grab = None;
                // The git sidebar sits right of the frame, past its separator.
                if (self.size.0 + 1..self.size.0 + self.git_sidebar_shown).contains(&usize::from(mouse.column)) && usize::from(mouse.row) < self.size.1 {
                    self.git_sidebar_mouse(mouse);
                }
            }
            Input::FocusGained => self.set_focus(id, true),
            Input::FocusLost => self.set_focus(id, false),
            _ => {}
        }
    }

    /// Copying, opening links and reading the clipboard happen on the computer of the terminal that typed, which in a
    /// remote session is not this one. A failure comes back as `Msg::TerminalFailed`.
    pub(super) fn ask_terminal(&self, request: Value) {
        if let Some(client) = self.clients.iter().find(|client| Some(client.id) == self.typing_client) {
            client.send(request);
        }
    }

    /// Terminals send an empty paste when their paste key finds no text, as with a screenshot in the clipboard.
    pub(super) fn paste_silently(&mut self) {
        if self.takes_silent_paste() && self.clients.iter().any(|client| Some(client.id) == self.typing_client && client.silent_paste) {
            self.silent_pastes += 1;
            self.silent_paste = Some((self.silent_pastes, self.editor.drafts));
            self.ask_terminal(json!({"paste_image": true, "silent": self.silent_pastes}));
        }
    }

    /// Whether the main prompt has the keys and can hold an image: a `!` command and a message to a subagent cannot.
    /// After Esc on a prompt just sent the editor stays free, since that prompt comes back only to an empty one.
    pub(super) fn takes_silent_paste(&self) -> bool {
        let prompt_coming_back = self.retract || self.retracting;
        self.panel.is_none()
            && !self.git_sidebar.focused
            && !self.transcript_nav.active
            && self.recording.is_none()
            && self.viewed.is_none()
            && !prompt_coming_back
            && !self.editor.expanded_text().starts_with('!')
    }

    fn set_focus(&mut self, id: u64, focused: bool) {
        if !focused {
            self.hover = None;
            self.pointer_hover = false;
        }
        if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
            client.focused = Some(focused);
            if !focused {
                client.reset_pointer();
            }
        }
    }

    /// Whether a terminal may have focus: one that never reported it counts.
    fn seen(&self) -> bool {
        self.clients.iter().any(|client| client.focused != Some(false))
    }

    pub(super) fn git_read_starts(&self, now: Instant, due: Option<Instant>, seen_due: Option<Instant>) -> bool {
        !self.clients.is_empty() && due.is_some_and(|due| now >= due || self.seen() && seen_due.is_some_and(|due| now >= due))
    }

    /// /detach: lets go of the terminal that typed it; the session and its other terminals go on.
    pub(super) fn detach(&mut self) {
        let Some(index) = self.clients.iter().position(|client| Some(client.id) == self.typing_client) else { return };
        let client = self.clients.remove(index);
        client.finish(&format!("Detached; the session keeps running. Return to it with: agent attach {}\n", self.session_id));
        self.invalidate_screens();
    }

    /// /env: without a name opens the environments of the terminal that typed it, with one moves that terminal to a
    /// new session there. A session that never got a message and has no other terminal ends instead of idling.
    pub(super) fn switch_environment(&mut self, name: &str) {
        let Some(index) = self.clients.iter().position(|client| Some(client.id) == self.typing_client) else { return };
        let place = &self.clients[index].place;
        if name.is_empty() {
            self.panel = Some(Panel::Environments { place: place.clone(), index: 0, naming: None, confirm: false });
            return;
        }
        if !place.environments.iter().any(|environment| environment == name) {
            let error = format!("No environment {name}. It must be one of your computers, online on the tailnet and running `agent serve --tailnet` (`agent service install`).");
            self.push(Item::Error(error));
            return;
        }
        let private = self.session_path.is_none();
        self.release_typing_client(|client| client.switch(name, private));
    }

    /// /move: packs the thread and its checkout off the UI thread, since ssh and rsync take seconds.
    pub(super) fn move_thread(&mut self, environment: &str) {
        let Some(path) = self.session_path.clone() else {
            return self.push(Item::Error("This session is not saved, so there is no thread to move.".into()));
        };
        if environment.is_empty() || environment == crate::tailnet::LOCAL {
            return self.push(Item::Error("Name the computer to move the thread to: /move <name>.".into()));
        }
        if let Err(error) = crate::tailnet::check(&self.settings, environment) {
            return self.push(Item::Error(error));
        }
        self.system("move", format!("Moving this thread to {environment}..."));
        let (settings, environment, cwd, id, events) = (self.settings.clone(), environment.to_string(), self.cwd.clone(), self.session_id.clone(), self.events.clone());
        std::thread::spawn(move || {
            let moved = crate::tailnet::move_thread(&settings, &environment, &cwd, Path::new(&path), &id);
            let _ = events.send(Msg::Moved(environment, moved));
        });
    }

    /// The thread goes on there: every terminal follows it, and this session ends.
    pub(super) fn moved(&mut self, environment: String, moved: Result<(), String>) {
        if let Err(error) = moved {
            return self.push(Item::Error(format!("The thread stays here: {error}")));
        }
        let goto = json!({"environment": environment, "session": self.session_id, "cwd": self.cwd, "resume": true});
        for client in std::mem::take(&mut self.clients) {
            client.goto(goto.clone());
        }
        self.quit = true;
    }

    /// Hands the terminal that typed the command to `goodbye`. A session that never got a message and has no other
    /// terminal ends instead of idling.
    pub(super) fn release_typing_client(&mut self, goodbye: impl FnOnce(server::Client)) {
        let Some(index) = self.clients.iter().position(|client| Some(client.id) == self.typing_client) else { return };
        goodbye(self.clients.remove(index));
        self.invalidate_screens();
        if !self.talked() && self.clients.is_empty() && self.working.is_none() {
            self.quit = true;
        }
    }

    pub(super) fn talked(&self) -> bool {
        self.session_path.as_ref().is_some_and(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains(r#""type":"message""#)))
    }

    /// One frame at the smallest attached size, sent to every client; a session without clients draws nothing.
    pub(super) fn draw(&mut self) {
        let Some(width) = self.clients.iter().map(|client| client.size.0).min() else { return };
        let height = self.clients.iter().map(|client| client.size.1).min().expect("a width means a client");
        self.git_sidebar_shown = self.git_sidebar_columns(width);
        if self.git_sidebar_shown == 0 {
            self.git_sidebar.focused = false;
        }
        self.size = (width - self.git_sidebar_shown, height);
        let (mut rows, cursor) = self.frame(self.size.0, height);
        if self.git_sidebar_shown > 0 {
            for (row, side) in rows.iter_mut().zip(self.git_sidebar_view(height)) {
                *row = truncate(row, self.size.0);
                row.push(span(" ".repeat(self.size.0 - line_width(row)), PLAIN));
                row.push(span("│", DIM));
                row.extend(side);
            }
        }
        for client in &mut self.clients {
            client.draw(rows.clone(), cursor, &self.settings.theme, self.pointer_hover, &self.kitty_placements);
        }
    }

    /// Every terminal draws the same frame, so one that needs animations still holds them still for all: motion can make
    /// its user ill, and the others only lose decoration.
    pub(super) fn reduced_motion(&self) -> bool {
        self.clients.iter().any(|client| client.reduced_motion(&self.settings.reduce_motion))
    }

    pub(super) fn invalidate_screens(&mut self) {
        for client in &mut self.clients {
            client.invalidate();
        }
    }

    /// OSC 0 sets the terminal's window and tab title.
    pub(super) fn set_title(&mut self, title: &str) {
        self.title = format!("\x1b]0;{}\x07", notify::printable(title));
        for client in &mut self.clients {
            client.queue(&self.title);
        }
    }

    pub(super) fn show_progress(&mut self, busy: bool) {
        for client in &mut self.clients {
            if let Some(sequence) = notify::progress(busy, |name| client.env(name)) {
                client.queue(&sequence);
            }
        }
    }

    pub(super) fn report_to_cmux(&mut self) {
        let status = if matches!(self.panel, Some(Panel::Permission { .. } | Panel::Ask(_))) {
            cmux::Status::NeedsInput
        } else if self.working.is_some() {
            cmux::Status::Running
        } else {
            cmux::Status::Idle
        };
        let resume = self.session_path.as_ref().map(|_| (self.session_id.clone(), self.cwd.clone()));
        if let Some(cmux) = &mut self.cmux {
            cmux.report(status, resume);
        }
    }

    pub(super) fn report_to_rex(&mut self) {
        let status = match &self.panel {
            Some(Panel::Permission { request, .. }) => notify::Status { state: "blocked", kind: Some("permission"), msg: format!("{} {}", request.question, request.brief()) },
            Some(Panel::Ask(ask)) => notify::Status { state: "blocked", kind: Some("question"), msg: ask.first_question().to_string() },
            _ if self.working.is_some() => notify::Status { state: "working", kind: None, msg: String::new() },
            _ => self.outcome.clone(),
        };
        if self.status_sent.as_ref() == Some(&status) {
            return;
        }
        for client in &mut self.clients {
            if let Some(sequence) = notify::program_status(&status, |name| client.env(name)) {
                client.queue(&sequence);
            }
        }
        self.status_sent = Some(status);
    }

    /// Desktop notification, sent only while the terminal is in the background; cmux decides that itself and also lists it in its sidebar.
    /// Rex notifies from the program status record instead, so it gets only `Push`, which has no subtitle.
    pub(super) fn notify(&mut self, subtitle: &str, body: &str) {
        if !self.settings.notifications {
            return;
        }
        if let Some(cmux) = &self.cmux {
            cmux.notify(subtitle, &notify::printable(body));
            return;
        }
        let has_status_record = |client: &server::Client| client.env("TERM_PROGRAM").as_deref() == Some("rex") && !subtitle.is_empty();
        for client in self.clients.iter_mut().filter(|client| client.focused != Some(true) && !has_status_record(client)) {
            let sequence = notify::sequence("agent", body, |name| client.env(name));
            client.queue(&sequence);
        }
    }

    /// Before `publish_shown`: the line that background work ended comes after the last change of its agents.
    pub(super) fn publish_agents(&mut self) {
        let runs = self.subagents.lock().unwrap().list.clone();
        let workflows = self.workflows.lock().unwrap().clone();
        self.stream.agents_changed(&runs, &workflows);
        let shells = self.terminals.lock().unwrap().list.iter().filter(|terminal| terminal.status() == TerminalStatus::Running).map(|terminal| terminal.id.clone()).collect();
        self.stream.shells_changed(shells);
    }

    /// What this session shows in the session lists of other computers, written when it changes.
    pub(super) fn publish_shown(&mut self) {
        let (state, detail) = match &self.panel {
            // Not request.detail: the command can carry a token, and Shown travels to the other computers.
            Some(Panel::Permission { request, .. }) => (State::Waiting, request.question.to_string()),
            Some(Panel::Ask(ask)) => (State::Waiting, ask.first_question().to_string()),
            _ if self.working.is_some() => (State::Working, String::new()),
            _ => match self.background_task() {
                Some(task) => (State::Background, task),
                None => (State::Ready, String::new()),
            },
        };
        let last = &self.shown;
        // The card is written to disk and cached on other computers. A question or task
        // description can repeat a private prompt verbatim.
        let detail = if self.session_path.is_none() { String::new() } else { detail };
        let seen = self.seen();
        let unseen = match (last.state, state) {
            (State::Working | State::Waiting, State::Ready | State::Background) => !seen,
            _ => last.unseen && !seen,
        };
        let now_ms = SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        let since = if state == last.state && last.since > 0 { last.since } else { now_ms };
        let shown = Shown { state, detail, unseen, added: self.git.added, removed: self.git.removed, since };
        // The work can also end after the turn's last line named it and before a card showed it.
        if (last.state == State::Background || self.stream.background) && state == State::Ready {
            self.stream.background_finished();
        }
        if shown != *last {
            crate::serve::write_shown(&self.home, &shown);
            self.shown = shown;
        }
    }
}
