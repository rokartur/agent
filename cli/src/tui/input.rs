use super::*;

impl App {
    /// pj's mouse selection over the transcript: release copies, a drag past its top or bottom scrolls.
    pub(super) fn mouse(&mut self, mouse: MouseEvent) {
        // frame draws no transcript under these, so the layout it left is not on screen.
        if matches!(self.panel, Some(Panel::Diff { .. } | Panel::Terminal { .. })) {
            return;
        }
        let visible = self.layout.transcript_rows;
        let row = mouse.row as usize;
        self.edge_drag = None;
        if mouse.kind == MouseEventKind::Moved {
            // No button is down: a release outside the window never arrived.
            self.scrollbar_grab = None;
            self.hover = Some((row, mouse.column as usize));
            return;
        }
        self.hover = Some((row, mouse.column as usize));
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            self.grab_scrollbar(row, mouse.column as usize);
        }
        if let Some(grab) = self.scrollbar_grab
            && matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left))
        {
            if mouse.kind == MouseEventKind::Up(MouseButton::Left) {
                self.scrollbar_grab = None;
            } else if row != grab.row {
                // Only a new row scrolls: one row can stand for hundreds of lines, so a sideways move must not snap to its first.
                self.drag_scrollbar(ScrollbarGrab { row, ..grab });
            }
            return;
        }
        // Picked on release: the prompt closes, and a release on what was under it would open a link there.
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            self.pressed_choice = self.layout.choice(row);
        }
        if mouse.kind == MouseEventKind::Up(MouseButton::Left)
            && let Some(choice) = self.pressed_choice.take()
        {
            if self.layout.choice(row) == Some(choice) {
                self.click_choice(choice);
            }
            return;
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) && self.layout.on_jump_pill(self.scroll, row, mouse.column as usize) {
            self.scroll = 0;
            return;
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            self.selecting_input = self.layout.on_input(row);
            // A press inside keeps the selection: `press` needs its last click to count double and triple clicks.
            if !self.selecting_input {
                self.input_selection = Selection::default();
            }
        }
        let wheel = matches!(mouse.kind, MouseEventKind::ScrollUp | MouseEventKind::ScrollDown);
        if wheel && self.layout.on_scrolling_panel(row) {
            let step = self.settings.scroll_lines as isize;
            self.scroll_panel(if mouse.kind == MouseEventKind::ScrollUp { -step } else { step });
            return;
        }
        if wheel && self.layout.on_input(row) {
            let step = self.settings.scroll_lines as isize;
            self.editor.scroll(self.layout.width, if mouse.kind == MouseEventKind::ScrollUp { -step } else { step });
            return;
        }
        if self.selecting_input && !wheel {
            self.input_mouse(mouse.kind, row, mouse.column);
            return;
        }
        match mouse.kind {
            MouseEventKind::ScrollUp => self.scroll += self.settings.scroll_lines,
            MouseEventKind::ScrollDown => self.scroll = self.scroll.saturating_sub(self.settings.scroll_lines),
            MouseEventKind::Down(MouseButton::Left) if row < visible => {
                let point = self.layout.transcript_point(self.scroll, row, mouse.column);
                let text = self.transcript_text(point.line);
                self.selection.press(point, &text);
            }
            MouseEventKind::Down(MouseButton::Left) => self.selection = Selection::default(),
            MouseEventKind::Drag(MouseButton::Left) if visible > 0 => {
                // Edge scroll stops at either end, so a drag whose button-up never arrives cannot scroll forever.
                let max_scroll = self.layout.transcript_total.saturating_sub(visible);
                if self.selection.dragging && row == 0 && self.scroll < max_scroll {
                    self.scroll += 1;
                    self.edge_drag = Some((mouse, Instant::now()));
                } else if self.selection.dragging && row >= visible && self.scroll > 0 {
                    self.scroll -= 1;
                    self.edge_drag = Some((mouse, Instant::now()));
                }
                let point = self.layout.transcript_point(self.scroll, row.min(visible - 1), mouse.column);
                let text = self.transcript_text(point.line);
                self.selection.drag(point, &text);
            }
            MouseEventKind::Up(MouseButton::Left) if self.selection.release() => {
                if self.settings.copy_on_select {
                    let text = self.selected_text();
                    self.copy_selection(&text);
                }
            }
            MouseEventKind::Up(MouseButton::Left) if row < visible => {
                if matches!(self.panel, Some(Panel::ImagePreview { .. })) {
                    self.panel = None;
                    return;
                }
                let point = self.layout.transcript_point(self.scroll, row, mouse.column);
                let line = self.transcript_line(point.line);
                if let Some((tag, _)) = thumbnails::attached_in(&self.attached_images, &line) {
                    self.panel = Some(Panel::ImagePreview { tag: tag.clone() });
                    return;
                }
                let Some(url) = link_at(&line, point.column) else { return };
                if url.starts_with("file://") {
                    self.ask_terminal(json!({"open_file": url}));
                } else {
                    self.ask_terminal(json!({"open": url}));
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let Some(line) = self.layout.panel_line(row) else { return };
                let Some(url) = link_at(line, mouse.column as usize) else { return };
                if url.starts_with("file://") {
                    self.ask_terminal(json!({"open_file": url}));
                } else {
                    self.ask_terminal(json!({"open": url}));
                }
            }
            _ => {}
        }
    }

    /// Takes hold of the scrollbar at this cell. A press off the thumb first brings the thumb's middle there.
    fn grab_scrollbar(&mut self, row: usize, column: usize) {
        self.scrollbar_grab = None;
        let Some((panel, bar)) = self.layout.scrollbar_at(self.scroll, row, column) else { return };
        let thumb = scrollbar_thumb(bar.total, bar.visible, bar.scroll);
        let at = row - bar.top;
        if thumb.contains(&at) {
            self.scrollbar_grab = Some(ScrollbarGrab { panel, below_top: at - thumb.start, row });
        } else {
            self.drag_scrollbar(ScrollbarGrab { panel, below_top: thumb.len() / 2, row });
        }
    }

    fn drag_scrollbar(&mut self, grab: ScrollbarGrab) {
        self.scrollbar_grab = Some(grab);
        let Some(bar) = self.layout.scrollbar(grab.panel, self.scroll) else { return };
        let scroll = scroll_at_thumb(bar.total, bar.visible, grab.row.saturating_sub(bar.top + grab.below_top));
        if grab.panel {
            self.panel_scroll = Some(bar.total - bar.visible - scroll);
        } else {
            self.scroll = scroll;
        }
    }

    /// Same selection as the transcript, over the editor rows; a drag outside them clamps to the edge row.
    pub(super) fn input_mouse(&mut self, kind: MouseEventKind, row: usize, column: u16) {
        let point = self.layout.input_point(row, column);
        let text: String = self.input_line(point.line).iter().map(|s| s.text.as_str()).collect();
        match kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.selection = Selection::default();
                self.input_selection.press(point, &text);
                let total = self.editor.render(self.layout.width).0.len();
                if let Some(row) = total.checked_sub(point.line + 1) {
                    self.editor.click(self.layout.width, row, point.column);
                }
                if self.input_selection.double_clicked() && self.editor.expand_clicked() {
                    self.input_selection = Selection::default();
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => self.input_selection.drag(point, &text),
            MouseEventKind::Up(MouseButton::Left) if self.input_selection.release() && self.settings.copy_on_select => {
                let text = self.input_selected_text();
                self.copy_selection(&text);
            }
            _ => {}
        }
    }

    pub(super) fn input_selected_text(&self) -> String {
        let Some((start, end)) = self.input_selection.range() else { return String::new() };
        let mut lines = Vec::new();
        for line in (end.line..=start.line).rev() {
            let (from, to) = self.input_selection.columns(line).expect("line is inside the range");
            lines.push(text_in(&self.input_line(line), from.max(self.editor.prefix().chars().count()), to).trim_end().to_string());
        }
        lines.join("\n")
    }

    /// Editor row `line`, counted up from the last row, prompt included like transcript gutters.
    /// Empty when a paste, slash command or transcript shrank the editor under a selection made earlier.
    pub(super) fn input_line(&self, line: usize) -> Line {
        let (mut rows, _) = self.editor.render(self.layout.width);
        let Some(index) = rows.len().checked_sub(line + 1) else { return Line::new() };
        rows.swap_remove(index)
    }

    pub(super) fn copy_selection(&mut self, text: &str) {
        if text.trim().is_empty() {
            self.hint = Some(("Selection is empty".into(), Instant::now()));
            return;
        }
        self.copy(text, Copied::Hint("Copied selection".into()));
    }

    pub(super) fn copy(&mut self, text: &str, copied: Copied) {
        self.ask_terminal(json!({"copy": text}));
        self.pending_copy = Some(copied);
    }

    /// Plain text of transcript line `line` (counted up from the last one) as rendered at the last frame's width.
    pub(super) fn transcript_text(&mut self, line: usize) -> String {
        self.transcript_line(line).iter().map(|s| s.text.as_str()).collect()
    }

    pub(super) fn transcript_line(&mut self, line: usize) -> Line {
        let (mut tail, _, _) = self.transcript_tail(self.layout.content_width, line + 1);
        let Some(index) = tail.len().checked_sub(line + 1) else { return Line::new() };
        tail.swap_remove(index)
    }

    /// shortcut: copies gutters at the start of each source line, except a user prompt's `❯ ` and indent; strip them if that gets in the way.
    pub(super) fn selected_text(&mut self) -> String {
        let Some((start, end)) = self.selection.range() else { return String::new() };
        let (tail, _, _) = self.transcript_tail(self.layout.content_width, start.line + 1);
        let mut rows = Vec::new();
        for line in (end.line..=start.line).rev() {
            let Some(index) = tail.len().checked_sub(line + 1) else { continue };
            let row = &tail[index];
            let (from, to) = self.selection.columns(line).expect("line is inside the range");
            let from = if row.first().is_some_and(|s| Style { bg: None, ..s.style } == PROMPT_LEAD) { from.max(2) } else { from };
            rows.push((row, from, to));
        }
        plain_text(&rows)
    }

    /// Paste lands in the input that has focus: an open panel's field, or the editor when no panel is open.
    pub(super) fn paste(&mut self, text: &str) {
        let line = text.replace(['\r', '\n'], " ");
        match self.panel.as_mut() {
            Some(Panel::Memory(memory)) => memory.paste(text),
            Some(Panel::Login(login)) => login.paste(text),
            Some(Panel::Ask(ask)) if self.editor.is_empty() => {
                self.panel_scroll = None;
                ask.paste(text);
            }
            Some(Panel::Permissions(PermissionsPanel { adding: Some(input), .. })) => input.insert(line.trim()),
            Some(Panel::Permission { note, .. }) => note.get_or_insert_with(|| Editor::document("")).insert(text),
            Some(
                Panel::Models { query, index, .. }
                | Panel::VoiceModels { query, index, .. }
                | Panel::ContextWindows { query, index, .. }
                | Panel::Accounts { query, index, .. }
                | Panel::History(HistoryPanel { query, index, .. })
                | Panel::Skills { query, index },
            ) => {
                query.insert(&line);
                *index = 0;
            }
            Some(Panel::Settings { row, query, focus }) => {
                *focus = SettingsFocus::Search;
                let query = query.get_or_insert_with(Editor::new);
                query.insert(&line);
                if let Some(&first) = matching_settings(&query.text()).first() {
                    *row = first;
                }
            }
            Some(Panel::Btw) => self.btw.as_mut().expect("the btw panel opens with a thread").input.insert(&line),
            Some(Panel::Headroom { input, .. } | Panel::Profiles { naming: Some(input), .. } | Panel::Environments { naming: Some(input), .. }) => input.insert(line.trim()),
            Some(Panel::ProfileSkills { query, index, .. }) => {
                query.insert(line.trim());
                *index = 0;
            }
            Some(panel) if !matches!(panel, Panel::Ask(_)) => {}
            _ if text.is_empty() => self.paste_silently(),
            _ => match crate::image::pasted_video(text) {
                Some(path) => {
                    let path = path.display().to_string();
                    self.video_frames.entry(path.clone()).or_insert_with(|| thumbnails::video_frame(Path::new(&path)));
                    self.editor.paste_video(&path);
                }
                None => self.editor.paste(text),
            },
        }
    }

    pub(super) fn key(&mut self, key: KeyEvent) {
        let key = self.keymap.latin(key);
        self.user_active_for_suggestion = true;
        if self.writing_past_question() {
            self.key_past_question(key);
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        if self.git_sidebar.focused && !matches!(self.panel, Some(Panel::Permission { .. } | Panel::Ask(_))) {
            self.git_sidebar_key(key);
            return;
        }
        if self.panel.is_none()
            && let Some((first, at)) = self.pending_chord.take()
            && at.elapsed() <= keybindings::CHORD_TIMEOUT
            && let Some(action) = self.keymap.resolve_chord(first, key)
        {
            self.run_key_action(action, alt);
            return;
        }
        if std::mem::take(&mut self.ctrl_x) && self.panel.is_none() {
            let ctrl_x = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);
            if let Some(action) = self.keymap.resolve_chord(ctrl_x, key) {
                self.run_key_action(action, alt);
                return;
            }
            if matches!(key.code, KeyCode::Char('o' | 'y')) && !self.auto_denials.is_empty() {
                return self.allow_denied(self.auto_denials.len() - 1, key.code == KeyCode::Char('y'));
            }
        }
        if self.panel.is_none() && self.keymap.starts_chord(key) && !(ctrl && key.code == KeyCode::Char('x') && !self.auto_denials.is_empty()) {
            self.pending_chord = Some((key, Instant::now()));
            return;
        }
        if ctrl && !alt && key.code == KeyCode::Char('x') && self.panel.is_none() {
            self.ctrl_x = true;
            return;
        }
        if self.panel.is_some() {
            self.panel_key(key);
            return;
        }
        if self.transcript_nav.active {
            self.transcript_nav_key(key);
            return;
        }
        if self.settings.editor_mode == "vim" && self.recording.is_none() {
            if self.editor.vim_mode() == editor::VimMode::Insert && key.code == KeyCode::Esc {
                self.editor.set_vim_mode(editor::VimMode::Normal);
                return;
            }
            if self.editor.vim_mode() == editor::VimMode::Normal {
                match self.editor.vim_normal_key(key, self.layout.width) {
                    editor::VimAction::Handled => return,
                    editor::VimAction::Submit => {
                        if ctrl {
                            self.send_now()
                        } else {
                            self.submit_editor(alt)
                        }
                        self.editor.set_vim_mode(editor::VimMode::Insert);
                        return;
                    }
                    editor::VimAction::Passthrough => {}
                }
            }
        }
        if self.recording.is_some() {
            match key.code {
                KeyCode::Enter => self.stop_recording(),
                KeyCode::Esc => self.recording.take().unwrap().cancel(),
                KeyCode::Char('c') if ctrl => self.recording.take().unwrap().cancel(),
                _ => {}
            }
            return;
        }
        let matches = self.menu_matches();
        let menu_len = matches.len();
        if menu_len > 0 && !(ctrl || alt || shift) {
            match key.code {
                KeyCode::Up => self.menu_index = (self.menu_index.min(menu_len - 1) + menu_len - 1) % menu_len,
                KeyCode::Down => self.menu_index = (self.menu_index.min(menu_len - 1) + 1) % menu_len,
                KeyCode::Tab if self.workspace_query().is_some() => {
                    let path = matches[self.menu_index.min(menu_len - 1)].0.clone();
                    self.accept_path(&path);
                }
                KeyCode::Enter if self.workspace_query().is_some() => {
                    let path = matches[self.menu_index.min(menu_len - 1)].0.clone();
                    self.accept_path(&path);
                    self.edit(key, ctrl, alt, shift);
                }
                KeyCode::Tab | KeyCode::Enter if self.file_query().is_some() => {
                    let path = &matches[self.menu_index.min(menu_len - 1)].0;
                    self.accept_path(path);
                }
                KeyCode::Tab if self.pr_query().is_some() => {
                    let name = matches[self.menu_index.min(menu_len - 1)].0.clone();
                    self.accept_pull_request(&name);
                }
                KeyCode::Tab if self.snippet_query().is_some() => {
                    let name = matches[self.menu_index.min(menu_len - 1)].0.clone();
                    self.accept_snippet(&name);
                }
                KeyCode::Enter if self.pr_query().is_some() || self.snippet_query().is_some() => self.edit(key, ctrl, alt, shift),
                // Prose holds `/api` and `/tmp`, so Enter there sends the prompt and only Tab picks a skill.
                KeyCode::Tab if self.skill_query().is_some() => {
                    let name = &matches[self.menu_index.min(menu_len - 1)].0;
                    self.accept_skill(name);
                }
                KeyCode::Enter if self.skill_query().is_some() => self.edit(key, ctrl, alt, shift),
                KeyCode::Tab => self.accept_slash(false),
                KeyCode::Enter => self.accept_slash(true),
                _ => self.edit(key, ctrl, alt, shift),
            }
            return;
        }
        self.edit(key, ctrl, alt, shift);
    }

    /// A question that arrives while the prompt holds a message waits until that message is sent, cleared or stashed.
    pub(super) fn writing_past_question(&self) -> bool {
        matches!(self.panel, Some(Panel::Ask(_))) && !self.editor.is_empty()
    }

    fn key_past_question(&mut self, key: KeyEvent) {
        let question = self.panel.take();
        self.key(key);
        if self.abort.load(Ordering::Relaxed) {
            if let Some(Panel::Ask(mut ask)) = question {
                ask.decline();
            }
            return;
        }
        if let Some(Panel::Login(login)) = &self.panel {
            login.cancel();
        }
        if self.panel.is_some() {
            self.hint = Some((ANSWER_FIRST.into(), Instant::now()));
        }
        self.panel = question;
    }

    /// What was typed into a declined question goes to the prompt. The question had the keys, so the prompt was empty.
    pub(super) fn keep_typed(&mut self, typed: &str, images: Vec<Value>) {
        if !typed.is_empty() {
            self.editor.insert(typed);
            self.images = images;
        }
    }

    /// The external editor of the terminal that types, as its user knows it.
    pub(super) fn editor_name(&self) -> String {
        let client = self.clients.iter().find(|client| Some(client.id) == self.typing_client).or(self.clients.last());
        let command = client.and_then(|client| ["VISUAL", "EDITOR"].iter().find_map(|name| client.env(name).filter(|value| !value.trim().is_empty())));
        let Some(command) = command else { return "$EDITOR".into() };
        let program = command.split_whitespace().next().unwrap_or_default().rsplit(['/', '\\']).next().unwrap_or_default();
        match program {
            "vi" | "vim" => "Vim".into(),
            "code" => "VS Code".into(),
            program => program.chars().take(1).flat_map(char::to_uppercase).chain(program.chars().skip(1)).collect(),
        }
    }

    pub(super) fn edit(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) {
        let before = self.editor.text();
        self.edit_key(key, ctrl, alt, shift);
        if self.editor.text() != before {
            self.menu_index = 0;
            self.input_selection = Selection::default();
            self.show_shortcuts = false;
            self.load_pull_requests();
        }
    }

    pub(super) fn save_history(&mut self, prompt: &str) {
        if self.session_path.is_none() || !self.history_allowed(prompt) {
            return;
        }
        if let Err(error) = history::append(&self.home.join(".agents"), history::Entry { prompt: prompt.to_string(), cwd: self.cwd.clone(), session: self.session_id.clone() }) {
            self.push(Item::Error(error));
        }
    }

    pub(super) fn edit_key(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) {
        if let Some(action) = self.keymap.resolve_override_single(key) {
            self.run_key_action(action, alt);
            return;
        }
        for (action, back) in [(keybindings::Action::NavBack, true), (keybindings::Action::NavForward, false)] {
            if self.keymap.is_bound(action, key) {
                return self.step_place(back);
            }
        }
        match key.code {
            KeyCode::Enter if shift || (alt && self.working.is_none()) => {
                if !self.keymap.is_overridden(keybindings::Action::ChatNewline) {
                    self.editor.newline();
                }
            }
            KeyCode::Char('j') if ctrl => {
                if !self.keymap.is_overridden(keybindings::Action::ChatNewline) {
                    self.editor.newline();
                }
            }
            // Windows reports AltGr as ctrl-alt, so a letter with both runs nothing. A key the user bound ran above.
            KeyCode::Char(ch) if ctrl && alt && ch.is_ascii_alphabetic() => {}
            KeyCode::Enter if ctrl && !self.keymap.is_overridden(keybindings::Action::ChatSendNow) => self.send_now(),
            KeyCode::Enter => {
                if !self.keymap.is_overridden(keybindings::Action::ChatSubmit) {
                    self.submit_editor(alt);
                }
            }
            KeyCode::Esc if self.show_shortcuts => self.show_shortcuts = false,
            KeyCode::Esc if self.viewed.is_some() => self.view_run(None),
            // Queued messages build on the prompt, so Esc keeps it and they go out after the abort.
            KeyCode::Esc if self.working.is_some() && self.editor.is_empty() && !answered(&self.entries) && self.steering.lock().unwrap().is_empty() && self.queued_commands.is_empty() => {
                self.retract = true;
                self.abort.store(true, Ordering::Relaxed);
            }
            KeyCode::Esc if self.working.is_some() => {
                if !self.abort.swap(true, Ordering::Relaxed) {
                    self.system("agent", "Interrupting...");
                }
            }
            KeyCode::Esc if self.stream.read_only().is_some() => self.hint = self.stream.read_only().map(|reason| (reason, Instant::now())),
            KeyCode::Esc if self.hint.as_ref().is_some_and(|(text, _)| text == REWIND_HINT) => {
                self.hint = None;
                let _ = self.commands.send(Command::RewindPoints);
            }
            KeyCode::Tab | KeyCode::Right if self.editor.ghost().is_some() => {
                self.editor.accept_ghost();
            }
            KeyCode::Esc if self.editor.ghost().is_some() => {
                self.editor.set_ghost(None);
            }
            KeyCode::Esc => self.hint = Some((REWIND_HINT.into(), Instant::now())),
            KeyCode::Char('c') if ctrl => self.ctrl_c(),
            // Ghostty sends Cmd+C here only with `keybind = performable:super+c=copy_to_clipboard`.
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::SUPER) => {
                self.copy_selected();
            }
            KeyCode::Char('b' | 'B') if key.modifiers.contains(KeyModifiers::SUPER | KeyModifiers::SHIFT) => {
                if let Err(error) = self.worktree("") {
                    self.push(Item::Error(error));
                }
            }
            KeyCode::Char('d') if ctrl && self.editor.is_empty() => self.quit = true,
            KeyCode::Char('o') if ctrl => {
                self.expanded = !self.expanded;
            }
            KeyCode::Char('l') if ctrl => self.invalidate_screens(),
            KeyCode::Char('g') if ctrl && !alt => self.open_external_editor(),
            KeyCode::Char('b') if ctrl && !alt && self.working.is_some() => _ = self.move_to_background(),
            KeyCode::Char('t') if ctrl && !alt => self.enter_transcript_nav(),
            KeyCode::Up if key.modifiers == KeyModifiers::SHIFT && self.steps_effort(keybindings::Action::ChatEffortUp) => self.step_effort(true),
            KeyCode::Down if key.modifiers == KeyModifiers::SHIFT && self.steps_effort(keybindings::Action::ChatEffortDown) => self.step_effort(false),
            KeyCode::Char('s') if ctrl && !alt => self.toggle_stash_draft(),
            KeyCode::Char('r') if ctrl => self.open_history(),
            KeyCode::BackTab => self.cycle_permission_mode(),
            KeyCode::Char('m') if alt && !ctrl => self.cycle_permission_mode(),
            KeyCode::Char('t') if alt && !ctrl => self.cycle_thinking(),
            KeyCode::Char('p') if alt && !ctrl => self.open_models(Setting::Model, "", ModelsBack::Close),
            KeyCode::Char('P') if alt && !ctrl => self.cycle_model(),
            KeyCode::Char('o') if alt && !ctrl => self.submit("/fast".into(), false),
            // Option+T and Option+P type these on a US Mac layout unless the terminal sends Option as Meta. Option+O's ø is a
            // Danish and Norwegian letter, so it stays text.
            KeyCode::Char('†') if cfg!(target_os = "macos") => self.cycle_thinking(),
            KeyCode::Char('π') if cfg!(target_os = "macos") => self.open_models(Setting::Model, "", ModelsBack::Close),
            KeyCode::Char('p') if ctrl => self.editor.up(self.layout.width),
            KeyCode::Char('n') if ctrl => self.editor.down(self.layout.width),
            #[cfg(unix)]
            KeyCode::Char('z') if ctrl && !alt && !key.modifiers.contains(KeyModifiers::SUPER) => self.ask_terminal(json!({"suspend": true})),
            KeyCode::Up if alt => {
                let steering = std::mem::take(&mut *self.steering.lock().unwrap());
                let draft = self.editor.text();
                let mut queued: Vec<String> = if draft.trim().is_empty() { Vec::new() } else { vec![draft] };
                let had_draft = !queued.is_empty();
                for (mut text, images, _) in steering.into_iter().chain(std::mem::take(&mut self.queued_commands)) {
                    let offset = self.images.len();
                    // Highest first: with offset 1, #1 becomes #2 only after the old #2 became #3.
                    for number in (1..=images.len()).rev() {
                        text = text.replace(&format!("[Image #{number}]"), &format!("[Image #{}]", number + offset));
                    }
                    self.images.extend(images);
                    queued.push(text);
                }
                if queued.len() > usize::from(had_draft) {
                    self.editor.set(&queued.join("\n\n"));
                }
            }
            KeyCode::Down if alt => self.scroll = 0,
            KeyCode::PageUp => self.scroll += self.layout.transcript_rows.max(1),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(self.layout.transcript_rows.max(1)),
            KeyCode::Up => self.editor.up(self.layout.width),
            KeyCode::Down if self.editor.is_empty() && (!self.pill_tabs().is_empty() || !footer_workflows(&self.workflows).is_empty()) => {
                self.panel = Some(Panel::Agents { row: 1 });
            }
            KeyCode::Down => self.editor.down(self.layout.width),
            KeyCode::Char('?') if self.editor.is_empty() => self.show_shortcuts = !self.show_shortcuts,
            KeyCode::Char('v') if ctrl || (cfg!(windows) && alt && !ctrl) => self.ask_terminal(json!({"paste_image": true})),
            _ => _ = self.editor.edit_key(key),
        }
    }

    fn submit_editor(&mut self, alt: bool) {
        if self.editor.text().trim().is_empty() {
            return;
        }
        if let Err(reason) = self.check_handoff_input(&self.editor.text(), false) {
            self.hint = Some((reason, Instant::now()));
            return;
        }
        let text = self.editor.take();
        if let Some(view) = &self.viewed {
            match view.run.message(&text) {
                Ok(()) => self.hint = Some((format!("Sent to {}", view.run.label), Instant::now())),
                Err(error) => {
                    self.editor.set(&text);
                    self.hint = Some((error, Instant::now()));
                }
            }
            return;
        }
        self.save_history(&text);
        self.submit(text, alt);
        if self.editor.is_empty() && self.images.is_empty() && self.stashed_draft.is_some() {
            self.restore_stashed_draft();
        }
    }

    fn send_now(&mut self) {
        let shell_draft = self.editor.text().starts_with('!');
        let idle = self.working.is_none();
        self.submit_editor(false);
        // Like Claude Code, a shell command only joins the queue.
        if !idle && !shell_draft && self.viewed.is_none() {
            self.send_waiting_now();
        }
    }

    fn run_key_action(&mut self, action: keybindings::Action, alt: bool) {
        use keybindings::Action;
        match action {
            Action::ChatSubmit => self.submit_editor(alt),
            Action::ChatSendNow => self.send_now(),
            Action::ChatNewline => self.editor.newline(),
            Action::ChatExternalEditor => self.open_external_editor(),
            Action::ChatStashDraft => self.toggle_stash_draft(),
            Action::ChatCycleMode => self.cycle_permission_mode(),
            Action::ChatCycleThinking => self.cycle_thinking(),
            Action::ChatEffortUp => self.step_effort(true),
            Action::ChatEffortDown => self.step_effort(false),
            Action::ChatOpenModels => self.open_models(Setting::Model, "", ModelsBack::Close),
            Action::ChatCyclePinnedModel => self.cycle_model(),
            Action::ChatFast => self.submit("/fast".into(), false),
            Action::ChatHistorySearch => self.open_history(),
            Action::ChatPasteImage => self.ask_terminal(json!({"paste_image": true})),
            Action::ChatHistoryPrev => self.editor.up(self.layout.width),
            Action::ChatHistoryNext => self.editor.down(self.layout.width),
            Action::TranscriptExpand => self.expanded = !self.expanded,
            Action::AppRedraw => self.invalidate_screens(),
            Action::AppSuspend => {
                #[cfg(unix)]
                self.ask_terminal(json!({"suspend": true}));
            }
            Action::GitReveal => self.reveal_git_row(),
            Action::NavBack => self.step_place(true),
            Action::NavForward => self.step_place(false),
            Action::ChatBackground => {
                if self.working.is_some() {
                    self.move_to_background();
                }
            }
        }
    }

    fn enter_transcript_nav(&mut self) {
        let total = self.layout.transcript_total;
        self.transcript_nav = TranscriptNav { active: true, line: total.saturating_sub(1), col: 0, anchor: None };
        self.selection = Selection::default();
    }

    fn transcript_nav_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let total = self.layout.transcript_total;
        let max_line = total.saturating_sub(1);
        let visible = self.layout.transcript_rows.max(1);
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.transcript_nav.active = false;
                self.transcript_nav.anchor = None;
                self.selection = Selection::default();
                return;
            }
            KeyCode::Char('[') => {
                let plain = hidden::visible(self.plain_transcript());
                self.ask_terminal(json!({"dump_scrollback": plain}));
                return;
            }
            KeyCode::Char('v') if !shift => {
                let plain = self.plain_transcript();
                self.ask_terminal(json!({"edit": {"text": plain, "readonly": true}}));
                return;
            }
            KeyCode::Char('V') => {
                if self.transcript_nav.anchor.is_some() {
                    self.transcript_nav.anchor = None;
                    self.selection = Selection::default();
                } else {
                    self.transcript_nav.anchor = Some((self.transcript_nav.line, 0, true));
                    self.sync_nav_selection();
                }
                return;
            }
            KeyCode::Char('s') | KeyCode::Char(' ') => {
                if self.transcript_nav.anchor.is_some() {
                    self.transcript_nav.anchor = None;
                    self.selection = Selection::default();
                } else {
                    self.transcript_nav.anchor = Some((self.transcript_nav.line, self.transcript_nav.col, false));
                    self.sync_nav_selection();
                }
                return;
            }
            KeyCode::Char('y') => {
                if self.transcript_nav.anchor.is_none() {
                    self.transcript_nav.anchor = Some((self.transcript_nav.line, 0, true));
                    self.sync_nav_selection();
                }
                let text = self.selected_text();
                if !text.is_empty() {
                    self.copy_selection(&text);
                }
                self.transcript_nav.anchor = None;
                self.selection = Selection::default();
                return;
            }
            // Ctrl+] is 0x1D without the Kitty protocol, which crossterm reads as Ctrl+5.
            KeyCode::Enter | KeyCode::Char(']' | '5') if key.code == KeyCode::Enter || ctrl => {
                let line = self.nav_line(self.transcript_nav.line);
                if let Some(url) = link_at(&line, self.transcript_nav.col).or_else(|| {
                    line.iter().find_map(|s| s.link.clone()).or_else(|| {
                        let full: String = line.iter().map(|s| s.text.as_str()).collect();
                        render::split_link(&full).map(|(_, u, _)| u.to_string())
                    })
                }) {
                    if url.starts_with("file://") {
                        self.ask_terminal(json!({"open_file": url}));
                    } else {
                        self.ask_terminal(json!({"open": url}));
                    }
                }
                return;
            }
            KeyCode::Char('k') | KeyCode::Up => {
                if shift && self.transcript_nav.anchor.is_none() {
                    self.transcript_nav.anchor = Some((self.transcript_nav.line, self.transcript_nav.col, false));
                }
                self.transcript_nav.line = self.transcript_nav.line.saturating_sub(1);
            }
            KeyCode::Char('j') | KeyCode::Down => {
                if shift && self.transcript_nav.anchor.is_none() {
                    self.transcript_nav.anchor = Some((self.transcript_nav.line, self.transcript_nav.col, false));
                }
                self.transcript_nav.line = (self.transcript_nav.line + 1).min(max_line);
            }
            KeyCode::Char('h') | KeyCode::Left => {
                if shift && self.transcript_nav.anchor.is_none() {
                    self.transcript_nav.anchor = Some((self.transcript_nav.line, self.transcript_nav.col, false));
                }
                self.transcript_nav.col = self.transcript_nav.col.saturating_sub(1);
            }
            KeyCode::Char('l') | KeyCode::Right => {
                if shift && self.transcript_nav.anchor.is_none() {
                    self.transcript_nav.anchor = Some((self.transcript_nav.line, self.transcript_nav.col, false));
                }
                self.transcript_nav.col += 1;
            }
            KeyCode::Char('w') => {
                let text = text_in(&self.nav_line(self.transcript_nav.line), 0, usize::MAX);
                let chars: Vec<char> = text.chars().collect();
                let mut c = self.transcript_nav.col.min(chars.len());
                while c < chars.len() && !chars[c].is_whitespace() {
                    c += 1;
                }
                while c < chars.len() && chars[c].is_whitespace() {
                    c += 1;
                }
                self.transcript_nav.col = c;
            }
            KeyCode::Char('b') => {
                let text = text_in(&self.nav_line(self.transcript_nav.line), 0, usize::MAX);
                let chars: Vec<char> = text.chars().collect();
                let mut c = self.transcript_nav.col.min(chars.len());
                while c > 0 && chars[c - 1].is_whitespace() {
                    c -= 1;
                }
                while c > 0 && !chars[c - 1].is_whitespace() {
                    c -= 1;
                }
                self.transcript_nav.col = c;
            }
            KeyCode::Char('{') => {
                for l in (0..self.transcript_nav.line).rev() {
                    let row = self.nav_line(l).iter().map(|s| s.text.as_str()).collect::<String>();
                    if row.trim_start().starts_with('❯') || row.trim_start().starts_with('>') {
                        self.transcript_nav.line = l;
                        self.transcript_nav.col = 0;
                        break;
                    }
                }
            }
            KeyCode::Char('}') => {
                for l in (self.transcript_nav.line + 1)..=max_line {
                    let row = self.nav_line(l).iter().map(|s| s.text.as_str()).collect::<String>();
                    if row.trim_start().starts_with('❯') || row.trim_start().starts_with('>') {
                        self.transcript_nav.line = l;
                        self.transcript_nav.col = 0;
                        break;
                    }
                }
            }
            KeyCode::PageUp => self.transcript_nav.line = self.transcript_nav.line.saturating_sub(visible),
            KeyCode::PageDown => self.transcript_nav.line = (self.transcript_nav.line + visible).min(max_line),
            _ => return,
        }
        // Keep cursor line scrolled into view.
        if total > visible {
            let max_scroll = total - visible;
            let top = max_scroll.saturating_sub(self.scroll);
            let bottom = top + visible - 1;
            if self.transcript_nav.line < top {
                self.scroll = max_scroll.saturating_sub(self.transcript_nav.line);
            } else if self.transcript_nav.line > bottom {
                self.scroll = max_scroll.saturating_sub(self.transcript_nav.line.saturating_sub(visible - 1));
            }
        }
        self.sync_nav_selection();
    }

    /// The transcript line at `line` counted from the top, as transcript mode counts.
    fn nav_line(&mut self, line: usize) -> Line {
        self.transcript_line(self.layout.transcript_total.saturating_sub(line + 1))
    }

    fn sync_nav_selection(&mut self) {
        let Some((from, column, whole_lines)) = self.transcript_nav.anchor else { return };
        let to = self.transcript_nav.line;
        let total = self.layout.transcript_total;
        let point = |line: usize, column| selection::Point { line: total.saturating_sub(line + 1), column };
        if whole_lines {
            self.selection.set(point(from.min(to), 0), point(from.max(to), usize::MAX / 2));
        } else {
            self.selection.set(point(from, column), point(to, self.transcript_nav.col));
        }
    }

    /// Formats the conversation transcript as plain Markdown for `[` scrollback dump and `v` external editor.
    pub(super) fn plain_transcript(&self) -> String {
        let mut out = Vec::new();
        for entry in &self.entries {
            match &entry.item {
                Item::User(text) => out.push(format!("## You\n\n{text}")),
                Item::Assistant { text, .. } if !text.trim().is_empty() => out.push(format!("## Agent\n\n{}", text.trim())),
                Item::Tool { name, input, result, .. } => {
                    let status = match result {
                        None => "running",
                        Some((_, false)) => "ok",
                        Some((_, true)) => "error",
                    };
                    out.push(format!("- `{name}` ({status}) {}", input));
                }
                Item::System { source, text, .. } => out.push(format!("* [{source}] {text}")),
                Item::Error(text) => out.push(format!("! Error: {text}")),
                _ => {}
            }
        }
        out.join("\n\n")
    }

    pub(super) fn open_external_editor(&mut self) {
        self.ask_terminal(json!({"edit": {"text": self.editor.expanded_text()}}));
    }

    pub(super) fn toggle_stash_draft(&mut self) {
        if !self.editor.is_empty() || !self.images.is_empty() {
            let (text, pastes) = self.editor.take_draft();
            let images = std::mem::take(&mut self.images);
            let previous = self.stashed_draft.replace(StashedDraft { text, pastes, images });
            if let Some(prev) = previous {
                self.editor.restore_draft(&prev.text, prev.pastes);
                self.images = prev.images;
            }
        } else {
            self.restore_stashed_draft();
        }
    }

    fn restore_stashed_draft(&mut self) {
        let Some(stashed) = self.stashed_draft.take() else { return };
        self.editor.restore_draft(&stashed.text, stashed.pastes);
        self.images = stashed.images;
    }

    /// Gives an image without a file on this computer one, which the preview opens and the agent can use.
    fn with_file(&mut self, mut block: Value) -> Value {
        if block[DROPPED_PATH].as_str().is_some_and(|path| Path::new(path).is_file()) {
            return block;
        }
        match crate::image::save(&block) {
            Ok(path) => block[DROPPED_PATH] = path.into(),
            Err(error) => self.hint = Some((error, Instant::now())),
        }
        block
    }

    pub(super) fn attach(&mut self, image: Result<Value, String>) {
        let image = image.map(|block| self.with_file(block));
        match (image, self.panel.as_mut()) {
            (Ok(block), Some(Panel::Ask(ask))) if self.editor.is_empty() => {
                self.panel_scroll = None;
                ask.attach(block);
            }
            (Ok(block), _) => {
                self.images.push(block);
                self.editor.insert(&format!("[Image #{}] ", self.images.len()));
                // The selection counts rows and columns the new text moves.
                self.input_selection = Selection::default();
            }
            (Err(error), _) => self.hint = Some((error, Instant::now())),
        }
    }

    /// The pasted images whose `[Image #n]` is still in `text`, each shown as a row under the prompt; the rest are dropped.
    pub(super) fn take_images(&mut self, text: &str) -> (Vec<Value>, Vec<String>) {
        let mut kept = Vec::new();
        let mut names = Vec::new();
        let mut tags = Vec::new();
        for (index, block) in std::mem::take(&mut self.images).into_iter().enumerate() {
            let tag = format!("[Image #{}]", index + 1);
            // A null holds the place of an image whose tag was deleted.
            // A window sends precisely the attachments it kept, without the terminal editor's placeholder tags.
            if (self.prompted_by.is_some() || text.contains(&tag)) && !block.is_null() {
                let dropped = block[DROPPED_PATH].as_str().map(String::from);
                names.push(dropped.as_deref().and_then(PromptDisplay::filename).unwrap_or_else(|| format!("Image {}", index + 1)));
                let full_tag = match &dropped {
                    Some(path) => format!("{tag} {path}"),
                    None => tag,
                };
                let asset = thumbnails::asset_from_block(thumbnails::next_image_id(), dropped.map(PathBuf::from), &block);
                self.attached_images.insert(full_tag.clone(), asset);
                tags.push(full_tag);
                kept.push(block);
            }
        }
        if !tags.is_empty() {
            self.push(Item::Images(tags));
        }
        (kept, names)
    }

    /// Drops the last prompt from the transcript and puts it back in the editor.
    pub(super) fn take_back(&mut self, mut point: RewindPoint) {
        if let Some(prompt) = self.entries.iter().rposition(|entry| matches!(entry.item, Item::User(_))) {
            // The transcript keeps what was typed (`/skill:x args`); the agent's copy is the expanded skill body.
            if let Item::User(typed) = &self.entries[prompt].item {
                point.text = typed.clone();
            }
            self.entries.truncate(prompt);
        }
        self.restore_draft(point);
    }

    /// Puts a rewound prompt back in an empty editor, with its images under their `[Image #n]` numbers again.
    pub(super) fn restore_draft(&mut self, point: RewindPoint) {
        if !self.editor.is_empty() {
            return;
        }
        let mut text = point.text;
        // A window sends its images without tags; the editor drops an image it has no tag for.
        if !text.contains("[Image #") {
            for n in 1..=point.images.len() {
                text.push_str(&format!(" [Image #{n}]"));
            }
        }
        self.editor.set(&text);
        let images = point.images.into_iter().map(|image| self.with_file(image)).collect();
        self.images = image_slots(&text, images);
    }

    pub(super) fn stop_recording(&mut self) {
        let recording = self.recording.take().unwrap();
        let events = self.events.clone();
        self.transcribing = Some(Instant::now());
        std::thread::spawn(move || {
            let _ = events.send(Msg::Transcribed(recording.transcribe()));
        });
    }

    pub(super) fn ctrl_c(&mut self) {
        if !self.settings.copy_on_select && self.copy_selected() {
            return;
        }
        self.silent_paste = None;
        if !self.editor.is_empty() {
            self.editor.set("");
            return;
        }
        if self.hint.as_ref().is_some_and(|(text, _)| text == EXIT_HINT) {
            self.abort.store(true, Ordering::Relaxed);
            self.quit = true;
            return;
        }
        self.hint = Some((EXIT_HINT.into(), Instant::now()));
    }

    /// Copies and clears the transcript or editor selection; false when nothing is selected.
    fn copy_selected(&mut self) -> bool {
        let text = if self.selection.range().is_some() { self.selected_text() } else { self.input_selected_text() };
        if text.trim().is_empty() {
            return false;
        }
        self.copy_selection(&text);
        self.selection = Selection::default();
        self.input_selection = Selection::default();
        true
    }

    /// Shift+Tab: ask, accept edits, plan, auto, and full access only in a session that started in it. Not saved to settings.
    pub(super) fn cycle_permission_mode(&mut self) {
        let plan = self.plan.lock().unwrap().clone();
        let mode = self.settings.permission_mode;
        if matches!(plan, Plan::Drafting) {
            self.set_plan(Plan::Off);
            self.apply_settings(|s| s.permission_mode = Mode::Auto);
        } else if mode == Mode::AcceptEdits && matches!(plan, Plan::Off) {
            self.set_plan(Plan::Drafting);
        } else {
            let cycle: &[Mode] = if self.full_access_in_cycle { &[Mode::Ask, Mode::AcceptEdits, Mode::Auto, Mode::FullAccess] } else { &[Mode::Ask, Mode::AcceptEdits, Mode::Auto] };
            self.apply_settings(|s| s.permission_mode = step(cycle, &mode, true));
        }
    }

    pub(super) fn cycle_thinking(&mut self) {
        let efforts = self.efforts();
        self.pick_effort(step(&efforts.levels, &efforts.current, true), false, None);
    }

    /// Whether Shift with an arrow still means `action`: in a draft of several rows it moves the cursor.
    fn steps_effort(&self, action: keybindings::Action) -> bool {
        !self.keymap.is_overridden(action) && self.editor.render(self.layout.width).0.len() == 1
    }

    fn step_effort(&mut self, up: bool) {
        self.pick_effort(self.efforts().moved(up), false, None);
    }

    /// Switches to the next pinned model, skipping pins missing from the catalog.
    pub(super) fn cycle_model(&mut self) {
        if self.settings.pinned_models.is_empty() {
            self.hint = Some((PIN_MODELS_HINT.into(), Instant::now()));
            return;
        }
        let catalog = self.client.catalog();
        if catalog.is_empty() {
            self.hint = Some((MODELS_STILL_LOADING.into(), Instant::now()));
            return;
        }
        let mut available = Vec::new();
        let mut missing = Vec::new();
        for key in &self.settings.pinned_models {
            match catalog.iter().find(|m| model_key(m) == *key) {
                Some(m) if !available.contains(&m.id) => available.push(m.id.clone()),
                Some(_) => {}
                None => missing.push(key.clone()),
            }
        }
        if !missing.is_empty() {
            self.warn("models", format!("Not available, skipped: {}", missing.join(", ")));
        }
        if available.is_empty() {
            return;
        }
        let model = step(&available, &self.settings.model, true);
        self.update_settings(|s| s.model = model);
        self.hint = Some((format!("Model: {}", self.settings.model), Instant::now()));
    }
}
