use super::*;
use std::borrow::Cow;
use std::ops::Range;

/// A long pasted steering or queued message would push the editor off screen; Alt+Up shows it whole.
const PENDING_LINES: usize = 3;
const PASTE_PREVIEW_LINES: usize = 6;

/// Where the last frame put each part of the screen, so mouse and keys hit what is drawn.
#[derive(Default)]
pub(super) struct Layout {
    /// Set while the open dialog is taller than the screen.
    pub panel_scroll: Option<PanelScroll>,
    pub width: usize,
    /// Transcript wrap width: `width` less the gap and scrollbar columns.
    pub content_width: usize,
    /// Transcript rows on screen.
    pub transcript_rows: usize,
    /// Transcript line count at `content_width`.
    pub transcript_total: usize,
    /// Screen row of the first shown editor row.
    pub input_top: usize,
    pub input_rows: usize,
    /// Editor rows hidden below the shown ones.
    pub input_below: usize,
    /// First editor row shown when the editor is taller than `EDITOR_ROWS`.
    pub editor_first: usize,
    /// Screen row of the open panel's first row.
    pub panel_top: usize,
    pub panel_lines: Vec<Line>,
    /// The option each of `panel_lines` belongs to.
    pub panel_choices: Vec<Option<usize>>,
    /// Screen row of the jump pill: the last transcript row.
    pub jump_row: usize,
}

/// A dialog that waits for the user. When it does not fit, only its `body` rows scroll; a blank row follows them.
#[derive(Default)]
pub(super) struct Dialog {
    pub lines: Vec<Line>,
    pub body: Range<usize>,
    /// The focused option's rows, inside `body`; empty when the options stay put below it.
    pub focus: Range<usize>,
    /// The rows of each option a click picks.
    pub choices: Vec<Range<usize>>,
}

#[derive(Clone, Copy)]
pub(super) struct PanelScroll {
    /// First body row, counted from the dialog's first row.
    pub top: usize,
    pub offset: usize,
    pub max: usize,
    /// Body rows on screen.
    pub page: usize,
    pub focus_hidden: bool,
}

impl PanelScroll {
    /// `asked` is where the user scrolled to; without it the view moves just enough to show `focus`.
    fn new(body: &Range<usize>, page: usize, focus: Range<usize>, asked: Option<usize>, last: usize) -> PanelScroll {
        let max = body.len() - page;
        let follow = if focus.is_empty() { last } else { last.max(focus.end.saturating_sub(page)).min(focus.start) };
        let offset = asked.unwrap_or(follow).min(max);
        PanelScroll { top: body.start, offset, max, page, focus_hidden: !focus.is_empty() && !(offset..offset + page).contains(&focus.start) }
    }
}

/// A scrollbar on screen; `scroll` counts lines up from the end.
pub(super) struct Scrollbar {
    pub top: usize,
    pub total: usize,
    pub visible: usize,
    pub scroll: usize,
}

impl Layout {
    /// The open dialog's scrollbar or the transcript's; None when everything fits or the thumb has no room to move.
    pub fn scrollbar(&self, panel: bool, transcript_scroll: usize) -> Option<Scrollbar> {
        let bar = if panel {
            let body = self.panel_scroll?;
            Scrollbar { top: self.panel_top + body.top, total: body.max + body.page, visible: body.page, scroll: body.max - body.offset }
        } else {
            Scrollbar { top: 0, total: self.transcript_total, visible: self.transcript_rows, scroll: transcript_scroll }
        };
        (bar.visible > 1 && bar.total > bar.visible).then_some(bar)
    }

    /// The scrollbar at this cell and whether it is the dialog's. The gap column beside a bar counts as the bar.
    pub fn scrollbar_at(&self, transcript_scroll: usize, row: usize, column: usize) -> Option<(bool, Scrollbar)> {
        if !(self.content_width..self.width).contains(&column) {
            return None;
        }
        let mut bars = [true, false].into_iter().filter_map(|panel| Some((panel, self.scrollbar(panel, transcript_scroll)?)));
        bars.find(|(_, bar)| (bar.top..bar.top + bar.visible).contains(&row))
    }

    pub fn on_scrolling_panel(&self, row: usize) -> bool {
        self.panel_scroll.is_some() && self.panel_line(row).is_some()
    }

    pub fn on_input(&self, row: usize) -> bool {
        (self.input_top..self.input_top + self.input_rows).contains(&row)
    }

    /// Transcript point under screen `row`, its line counted up from the last one.
    pub fn transcript_point(&self, scroll: usize, row: usize, column: u16) -> Point {
        Point { line: scroll + self.transcript_rows - 1 - row, column: column as usize }
    }

    /// Editor point under screen `row`, counted up from the last editor row; a row outside the editor clamps to its edge row.
    pub fn input_point(&self, row: usize, column: u16) -> Point {
        let row = row.clamp(self.input_top, self.input_top + self.input_rows - 1) - self.input_top;
        Point { line: self.input_below + self.input_rows - 1 - row, column: column as usize }
    }

    /// The pill sits centered on `jump_row` while the view is scrolled up.
    pub fn on_jump_pill(&self, scroll: usize, row: usize, column: usize) -> bool {
        let pill = line_width(&vec![span(jump_pill(), PLAIN)]);
        let start = self.content_width.saturating_sub(pill) / 2;
        scroll > 0 && self.transcript_rows > 0 && row == self.jump_row && (start..start + pill).contains(&column)
    }

    pub fn panel_line(&self, row: usize) -> Option<&Line> {
        row.checked_sub(self.panel_top).and_then(|at| self.panel_lines.get(at))
    }

    /// The option of the open question or permission on screen `row`.
    pub fn choice(&self, row: usize) -> Option<usize> {
        row.checked_sub(self.panel_top).and_then(|at| *self.panel_choices.get(at)?)
    }
}

impl App {
    /// The session: transcript, then status, open panel or slash menu, editor and footer pinned to the last rows.
    pub(super) fn frame(&mut self, width: usize, height: usize) -> (Vec<Line>, Option<(u16, u16)>) {
        let ascii = self.settings.glyphs == "ascii";
        let ambiguous_wide = !ascii && self.settings.glyphs == "auto" && self.clients.iter().any(|client| client.ambiguous_wide);
        let glyphs_changed = render::set_glyph_mode(ascii, ambiguous_wide);
        if hidden::set_shown(self.settings.show_hidden_characters && !self.hides_hidden_characters()) || glyphs_changed {
            // Codes and glyphs change what every row holds, so the cached ones and the selections in them are out of date.
            for entry in &mut self.entries {
                entry.cache = None;
            }
            markdown::forget_blocks();
            forget_thinking();
            if let Some(view) = &mut self.viewed {
                view.loaded = None;
            }
            match &mut self.panel {
                Some(Panel::Diff { files, index, lines, .. }) => *lines = diff::diff_lines(&files[*index]),
                Some(Panel::Terminal { loaded, .. }) => *loaded = None,
                _ => {}
            }
            (self.selection, self.input_selection) = Default::default();
        }
        if matches!(self.panel, Some(Panel::Diff { .. })) {
            return (self.diff_view(width, height), None);
        }
        if matches!(self.panel, Some(Panel::Terminal { .. })) {
            return (self.terminal_view(width, height), None);
        }
        let mut bottom: Vec<Line> = Vec::new();
        let steering: Vec<String> = self.steering.lock().unwrap().iter().map(|(text, _, _)| text.clone()).collect();
        let queued: Vec<String> = self.queued_commands.iter().map(|(text, _, _)| text.clone()).collect();
        if !steering.is_empty() || !queued.is_empty() {
            bottom.push(Vec::new());
            for (name, when, messages) in [("Steering", "model reads it after the current tool", steering), ("Queued", "sent when the turn ends", queued)] {
                if messages.is_empty() {
                    continue;
                }
                bottom.push(vec![span(format!("  {name}"), TOOL_NAME.bold()), span(format!(" · {when}"), DIM)]);
                for text in &messages {
                    let mut rows = prompt_rows(text, MUTED, width);
                    // One hidden row would cost the same row as its "… more" note.
                    if rows.len() > PENDING_LINES + 1 {
                        let hidden = rows.len() - PENDING_LINES;
                        rows.truncate(PENDING_LINES);
                        rows.push(vec![span(format!("  … {hidden} more lines"), DIM)]);
                    }
                    bottom.extend(rows);
                }
            }
            bottom.push(vec![span(format!("  {ALT}+Up to edit · {} to send now", self.keymap.keys_label(keybindings::Action::ChatSendNow)), DIM)]);
        }
        if let Some(recording) = &self.recording {
            bottom.push(Vec::new());
            bottom.push(recording_line(recording.started.elapsed()));
        } else if let Some(started) = self.transcribing {
            bottom.push(Vec::new());
            bottom.push(self.status_line(TRANSCRIBING, started));
        }
        let todos = todo_lines(&self.todos.lock().unwrap());
        let has_todos = !todos.is_empty();
        bottom.extend(todos);
        let shells = self.terminals.lock().unwrap().running();
        let agents = footer_agents(&self.subagents.lock().unwrap());
        let sessions = self.started_sessions.len();
        let scheduled = self.crons.lock().unwrap().jobs().len();
        let workflows = footer_workflows(&self.workflows);
        let pills = self.pill_tabs().len();
        if pills == 0 && workflows.is_empty() && matches!(self.panel, Some(Panel::Agents { .. })) {
            self.panel = None;
        }
        // Agents moves focus among the background rows below the composer. Every other
        // panel owns the bottom of the screen and supplies its own cursor, if any.
        let show_composer = matches!(self.panel, None | Some(Panel::Agents { .. })) || self.writing_past_question();
        let mut panel_cursor = None;
        let mut panel_top = 0;
        let mut dialog = Dialog::default();
        match &self.panel {
            Some(panel) => {
                if matches!(panel, Panel::Settings { .. } | Panel::SettingChoices { .. } | Panel::SettingsInfo(_)) {
                    bottom.clear();
                }
                dialog = self.dialog(panel, width, height);
                let at = take_cursor(&mut dialog.lines);
                if let Some((_, y)) = at.filter(|(_, y)| dialog.body.contains(y)) {
                    dialog.focus = y..y + 1;
                }
                panel_top = bottom.len();
                panel_cursor = at.map(|(x, y)| (x, panel_top + y));
                bottom.extend(dialog.lines.iter().cloned());
            }
            None => {
                let menu = self.menu(width);
                // Todos keep one blank line above the editor; the menu brings its own.
                if has_todos && menu.is_empty() {
                    bottom.push(Vec::new());
                }
                bottom.extend(menu);
            }
        }
        // shortcut: about 4 chars per token for the request still streaming; tool inputs are not counted until its usage arrives.
        let output = self.prompt_usage.output + self.streamed_chars as u64 / 4;
        self.shown_output = if self.reduced_motion() { output } else { count_toward(self.shown_output, output) };
        // "turn" draws this status in the transcript, as the row the turn folds to.
        let live = if !show_composer || matches!(self.panel, Some(Panel::Ask(_))) || self.settings.group_tools == "turn" {
            None
        } else {
            self.live_status(working_label(self.entries.last().map(|e| &e.item)))
        };
        if let Some((mut status, stats)) = live {
            if bottom.last().is_some_and(|line| !line.is_empty()) {
                bottom.push(Vec::new());
            }
            status.push(span(format!(" ({stats})"), MUTED));
            bottom.push(status);
        }
        if bottom.is_empty() {
            bottom.push(Vec::new());
        }
        if self.layout.width != width {
            // The selection counts wrapped rows, which a new width renumbers; input_line would index past them.
            self.input_selection = Selection::default();
        }
        if show_composer && let Some((_, paste)) = self.editor.paste_at_cursor() {
            bottom.extend(paste_preview(paste, width, height));
        }
        let mut box_top = bottom.len();
        let (input_rows, editor_first, below, mut cursor) = if show_composer {
            let (mut editor_rows, (cursor_x, cursor_row)) = self.editor.render(width);
            if self.editor.is_empty() && self.editor.ghost().is_none() {
                editor_rows[0].push(span("Ask, /command, @file", DIM));
            }
            if let Some(tail) = self.completion_tail() {
                let row = &mut editor_rows[cursor_row];
                let room = width.saturating_sub(line_width(row) + 1);
                row.extend(truncate(&vec![span(tail, DIM)], room));
            }
            let shown = editor_rows.len().min(EDITOR_ROWS);
            let editor_first = self.layout.editor_first.clamp((cursor_row + 1).saturating_sub(shown), cursor_row).min(editor_rows.len() - shown);
            let below = editor_rows.len() - editor_first - shown;
            editor_rows.truncate(editor_first + shown);
            editor_rows.drain(..editor_first);
            for (row, line) in editor_rows.iter_mut().enumerate() {
                if let Some((from, to)) = self.input_selection.columns(below + shown - 1 - row) {
                    *line = select(line, from, to);
                }
            }
            let focus = match self.panel {
                Some(Panel::Agents { row }) => Some(row.min(pills + workflows.len())),
                _ => None,
            };
            let pill_focus = focus.filter(|row| (1..=pills).contains(row)).map(|row| row - 1);
            let bg = background_line(shells, agents, sessions, scheduled, self.viewed.as_ref().map(|view| view.run.label.as_str()), pill_focus);
            if self.show_shortcuts {
                bottom.extend(editor_rows);
                bottom.extend(shortcuts_rows(width));
            } else {
                bottom.extend(prompt_box(editor_rows, bg, self.footer_hint(), width));
            }
            let cursor = Some((cursor_x, box_top + cursor_row - editor_first));
            let workflow_focus = focus.and_then(|row| row.checked_sub(1 + pills));
            bottom.extend(workflow_rows(&workflows, workflow_focus, width));
            (shown, editor_first, below, cursor)
        } else {
            self.selecting_input = false;
            self.input_selection = Selection::default();
            (0, self.layout.editor_first, 0, panel_cursor)
        };

        let mut panel_choices = vec![None; dialog.lines.len()];
        for (choice, rows) in dialog.choices.iter().enumerate() {
            panel_choices[rows.clone()].fill(Some(choice));
        }
        let mut panel_scroll = None;
        if bottom.len() > height && !dialog.body.is_empty() {
            // Queued messages and todos make room before the dialog has to scroll.
            bottom.drain(..panel_top);
            box_top -= panel_top;
            cursor = cursor.map(|(x, y)| (x, y - panel_top));
            panel_top = 0;
            let body = dialog.body.clone();
            // shortcut: under 3 body rows the options below are cut off instead, scroll the whole dialog if such small terminals matter.
            let page = body.len().saturating_sub(bottom.len().saturating_sub(height)).max(body.len().min(3));
            if page < body.len() {
                let focus = dialog.focus.start.saturating_sub(body.start)..dialog.focus.end.saturating_sub(body.start);
                let last = self.layout.panel_scroll.map_or(0, |scroll| scroll.offset);
                let scroll = PanelScroll::new(&body, page, focus, self.panel_scroll, last);
                let hidden = scroll.max;
                bottom[body.end] = truncate(&vec![span(scroll_note(scroll), MUTED)], width);
                bottom.drain(body.start + scroll.offset + page..body.end);
                bottom.drain(body.start..body.start + scroll.offset);
                panel_choices.drain(body.start + scroll.offset + page..body.end);
                panel_choices.drain(body.start..body.start + scroll.offset);
                for (row, glyph) in bottom[body.start..].iter_mut().zip(scrollbar(body.len(), page, hidden - scroll.offset)) {
                    let pad = width.saturating_sub(line_width(row) + 1);
                    row.push(span(format!("{}{glyph}", " ".repeat(pad)), DIM));
                }
                cursor = match cursor {
                    Some((x, y)) if y >= body.end => Some((x, y - hidden)),
                    Some((x, y)) if y >= body.start => (scroll.offset..scroll.offset + page).contains(&(y - body.start)).then(|| (x, y - scroll.offset)),
                    above => above,
                };
                box_top -= hidden;
                dialog.lines = bottom[..dialog.lines.len() - hidden].to_vec();
                panel_scroll = Some(scroll);
            }
        }
        let room = height.saturating_sub(bottom.len());
        // The last two columns are kept for a gap and the scrollbar, so text does not rewrap when it appears.
        let content_width = width.saturating_sub(2);
        let (mut transcript, mut total, mut prompts) = self.transcript_tail(content_width, room + self.scroll);
        // Scroll counts lines up from the bottom, so a scrolled-up view or a drag in progress moves by what streamed in or folded away below it.
        let (last_total, last_width) = (self.layout.transcript_total, self.layout.content_width);
        // A new width rewraps every line, so the selected lines no longer hold the selected text.
        if content_width != last_width {
            self.selection = Selection::default();
            self.edge_drag = None;
        }
        if content_width == last_width && total != last_total {
            let moved = total as isize - last_total as isize;
            self.selection.shift(moved);
            if self.scroll > 0 || self.selection.dragging {
                self.scroll = self.scroll.saturating_add_signed(moved);
                (transcript, total, prompts) = self.transcript_tail(content_width, room + self.scroll);
            }
        }
        self.scroll = self.scroll.min(transcript.len().saturating_sub(room));
        let end = transcript.len() - self.scroll;
        let start = end.saturating_sub(room);
        let mut rows: Vec<Line> = transcript[start..end].to_vec();
        let visible = rows.len();
        // Sticky header: the prompt of the turn at the top of the view, once its first line scrolls out above.
        if let Some(&(_, index)) = prompts.iter().find(|(top, _)| *top >= self.scroll + visible) {
            // shortcut: clicks and selection on the pinned rows hit the transcript lines under them.
            let prompt = self.entries[index].lines(content_width, self.expanded, self.expanded && self.settings.expand_thinking, self.settings.inline_diffs, &self.cwd);
            pin_prompt(&mut rows, prompt, content_width);
        }
        for (row, line) in rows.iter_mut().enumerate() {
            if let Some((from, to)) = self.selection.columns(self.scroll + visible - 1 - row) {
                *line = select(line, from, to);
            }
        }
        // Padded first so a short transcript still puts the pill row right above the editor.
        rows.resize(room, Vec::new());
        // Floating top-right corner box with directory, git, model/effort/account, usage and active modes.
        let corner_rows = self.corner();
        let mut corner = if corner_rows.is_empty() { Vec::new() } else { framed(corner_rows, content_width.saturating_sub(1)) };
        if room < corner.len() && matches!(self.panel, Some(Panel::Settings { .. } | Panel::SettingChoices { .. } | Panel::SettingsInfo(_) | Panel::Profiles { .. } | Panel::ProfileSkills { .. })) {
            corner.clear();
        }
        for (row, line) in rows.iter_mut().zip(&corner) {
            *row = overlay_right(row, [vec![span(" ", PLAIN)], line.clone()].concat(), content_width);
        }
        let mut composer_preview = None;
        if show_composer && let Some((asset, png_base64)) = self.composer_preview() {
            let (cols, image_rows) = thumbnails::fit_cells(asset.dimensions, (content_width / 3).min(32), 6);
            if image_rows + 2 <= room && cols + 5 <= content_width {
                // A terminal without Kitty graphics shows the file name where the picture would be.
                let name = asset.path.as_deref().and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                let mut inside = vec![vec![span(" ".repeat(cols), PLAIN)]; image_rows];
                inside[image_rows / 2] = truncate(&vec![span(name, DIM)], cols);
                let boxed = framed(inside, content_width);
                let top = room - boxed.len();
                for (row, line) in rows[top..].iter_mut().zip(boxed) {
                    *row = overlay_right(row, line, content_width);
                }
                composer_preview = Some(thumbnails::KittyPlacement { id: asset.id, row: top + 1, col: content_width - cols - 2, cols, rows: image_rows, png_base64 });
            }
        }
        let jump_row = rows.len().saturating_sub(1);
        if let (true, Some(row)) = (self.scroll > 0, rows.get_mut(jump_row)) {
            *row = overlay_center(row, vec![span(jump_pill(), BRIGHT.on_rgb(0x373737))], content_width);
        }
        for (row, glyph) in scrollbar(total, visible, self.scroll).into_iter().enumerate() {
            let pad = content_width.saturating_sub(line_width(&rows[row]));
            rows[row].push(span(format!("{} {glyph}", " ".repeat(pad)), DIM));
        }
        // Everything above an open dialog fades, so the eye lands on the dialog.
        let dims = !show_composer && self.settings.dim_behind_dialogs;
        if dims {
            render::dim(&mut rows);
            render::dim(&mut bottom[..panel_top]);
        }
        self.layout = Layout {
            width,
            content_width,
            transcript_rows: visible,
            transcript_total: total,
            input_top: rows.len() + box_top,
            input_rows,
            input_below: below,
            editor_first,
            panel_top: rows.len() + panel_top,
            panel_lines: dialog.lines,
            panel_choices,
            panel_scroll,
            jump_row,
        };
        let cursor = cursor.map(|(x, y)| (x as u16, (rows.len() + y).min(height.saturating_sub(1)) as u16));
        let transcript_area = rows.len();
        rows.extend(bottom);
        rows.truncate(height);
        self.kitty_placements.clear();
        self.kitty_placements.extend(composer_preview);
        for (r, line) in rows.iter().take(transcript_area).enumerate() {
            if let Some((_, asset)) = thumbnails::attached_in(&self.attached_images, line)
                && let Some(b64) = &asset.png_base64
            {
                let col = (line_width(line) + 1).min(content_width.saturating_sub(4));
                if col + 4 <= content_width {
                    let (cols, thumb_rows) = thumbnails::fit_cells(asset.dimensions, 4, 1);
                    self.kitty_placements.push(thumbnails::KittyPlacement { id: asset.id, row: r, col, cols, rows: thumb_rows, png_base64: b64.clone() });
                }
            }
        }
        if let Some(Panel::ImagePreview { tag }) = &self.panel
            && let Some(asset) = self.attached_images.get(tag)
            && let Some(b64) = &asset.png_base64
        {
            let preview_top = self.layout.panel_top + 2;
            let (preview_cols, preview_rows) = thumbnails::fit_cells(asset.dimensions, width.saturating_sub(6), self.layout.panel_lines.len().saturating_sub(3));
            if preview_rows > 0 && preview_cols > 0 && preview_top + preview_rows <= height {
                self.kitty_placements.push(thumbnails::KittyPlacement {
                    id: asset.id.saturating_add(100_000),
                    row: preview_top,
                    col: 2,
                    cols: preview_cols,
                    rows: preview_rows,
                    png_base64: b64.clone(),
                });
            }
        }
        if let Some(bar) = self.active_scrollbar() {
            for row in rows.iter_mut().skip(bar.top).take(bar.visible) {
                thicken_scrollbar(row);
            }
        }
        self.pointer_hover = false;
        if let Some((hrow, hcol)) = self.hover
            && hrow < rows.len()
        {
            let on_jump_pill = self.layout.on_jump_pill(self.scroll, hrow, hcol);
            let hovered_link = if on_jump_pill { None } else { render::link_target_at(&rows[hrow], hcol) };
            let choice = self.layout.choice(hrow);
            for row in (0..rows.len()).filter(|row| choice.is_some() && self.layout.choice(*row) == choice) {
                let pad = width.saturating_sub(line_width(&rows[row]));
                rows[row].push(span(" ".repeat(pad), PLAIN));
                rows[row].iter_mut().for_each(|piece| piece.style = piece.style.on(238));
            }
            self.pointer_hover = on_jump_pill || hovered_link.is_some() || choice.is_some();
            if let Some((url, link_id)) = hovered_link {
                if let Some(id) = link_id {
                    render::highlight_link(&mut rows, id);
                }
                if rows.len() > 1 {
                    let tooltip_row = if hrow > 0 { hrow - 1 } else { 1 };
                    let tooltip = render::link_tooltip_line(&url, width.saturating_sub(2));
                    rows[tooltip_row] = render::overlay_at(&rows[tooltip_row], tooltip, hcol, width);
                    // A link of the dialog itself keeps its tooltip bright.
                    if dims && hrow.max(tooltip_row) < self.layout.panel_top {
                        render::dim(&mut rows[tooltip_row..=tooltip_row]);
                    }
                }
            }
        }
        let rows = rows.iter().map(|row| truncate(row, width)).collect();
        (rows, cursor)
    }

    /// The scrollbar the mouse holds, or else the one under it.
    fn active_scrollbar(&self) -> Option<Scrollbar> {
        if let Some(grab) = self.scrollbar_grab {
            return self.layout.scrollbar(grab.panel, self.scroll);
        }
        let (row, column) = self.hover?;
        self.layout.scrollbar_at(self.scroll, row, column).map(|(_, bar)| bar)
    }

    /// Whether an attached terminal opted out of the codes for hidden characters. One frame goes to every terminal, so one is enough.
    pub(super) fn hides_hidden_characters(&self) -> bool {
        self.clients.iter().any(|client| hidden::opted_out(|name| client.env(name)))
    }

    /// The last `needed` transcript lines (or all of them if there are fewer), the transcript's total line count,
    /// and every user prompt as (its top line counted up from the last line, its entry index), nearest the bottom first.
    /// While a subagent is viewed, its session stands in for the transcript, so scrolling, selection and copy follow it.
    pub(super) fn transcript_tail(&mut self, width: usize, needed: usize) -> (Vec<Line>, usize, Vec<(usize, usize)>) {
        if let Some(view) = &mut self.viewed {
            let lines = view.lines(width, &self.cwd);
            return (lines[lines.len().saturating_sub(needed)..].to_vec(), lines.len(), Vec::new());
        }
        let expanded = self.expanded;
        let thinking = expanded && self.settings.expand_thinking;
        let spinner = self.working.map(|started| crate::spinner::FRAMES[(started.elapsed().as_millis() / ANIMATION_TICK.as_millis()) as usize % crate::spinner::FRAMES.len()]);
        let still = self.reduced_motion();
        let mut chunks: Vec<Vec<Line>> = Vec::new();
        let mut count = 0;
        let mut prompts = Vec::new();
        // Nearest rendered entry below; empty ones (a reply of only whitespace) must not split tool or log runs.
        let mut below = None;
        let runs = if expanded {
            Vec::new()
        } else {
            let inline_diffs = self.settings.inline_diffs;
            let drawn: Vec<bool> = self.entries.iter_mut().map(|entry| !entry.lines(width, expanded, thinking, inline_diffs, &self.cwd).is_empty()).collect();
            folded_runs(&self.entries.iter().map(|entry| &entry.item).zip(drawn).collect::<Vec<_>>(), &self.settings.group_tools)
        };
        let mut folded_into = vec![None; self.entries.len()];
        for (run, members) in runs.iter().enumerate() {
            for &member in members {
                folded_into[member] = Some(run);
            }
        }
        let turn = self.settings.group_tools == "turn";
        let current_turn = self.entries.iter().rposition(|entry| matches!(entry.item, Item::User(_))).unwrap_or(0);
        // "turn" moves a turn's Done line into the row its run folds to.
        let mut turn_end = vec![None; runs.len()];
        let mut moved = vec![false; self.entries.len()];
        let mut live = if turn { self.live_status(WORKING).map(|status| (status, self.live_preview(width))) } else { None };
        // Until the turn has a run to fold, its status row stands alone under the transcript.
        if live.is_some() && !runs.iter().any(|members| members[0] >= current_turn) {
            let ((mut row, stats), preview) = live.take().unwrap();
            row.push(span(format!(" · {stats}"), DIM));
            let rows: Vec<Line> = [Some(Vec::new()), Some(row), preview].into_iter().flatten().collect();
            if count < needed {
                chunks.push(rows.clone());
            }
            count += rows.len();
        }
        for (run, members) in runs.iter().enumerate().filter(|_| turn) {
            let last = members[members.len() - 1];
            let end = self.entries[last..].iter().position(|entry| matches!(entry.item, Item::User(_) | Item::Done { .. })).map(|offset| last + offset);
            turn_end[run] = end.filter(|&at| matches!(self.entries[at].item, Item::Done { .. }));
            if let Some(at) = turn_end[run] {
                moved[at] = true;
            }
        }
        for index in (0..self.entries.len()).rev() {
            if moved[index] {
                continue;
            }
            let gap = below.is_some_and(|below: usize| blank_between(&self.entries[index].item, &self.entries[below].item));
            let is_prompt = matches!(self.entries[index].item, Item::User(_));
            let running = match (&self.entries[index].item, folded_into[index]) {
                (Item::Tool { result: None, started, .. }, None) => Some(*started),
                _ => None,
            };
            let last = index == self.entries.len() - 1;
            let done_for = matches!(self.entries[index].item, Item::Done { .. }).then(|| self.turn_ended.filter(|_| last && !still).map_or(DONE_FLASH, |ended| ended.elapsed()));
            let lines = match folded_into[index] {
                Some(run) if runs[run][0] != index => continue,
                Some(run) => {
                    let mut preview = None;
                    let state = turn.then(|| match turn_end[run] {
                        None if runs[run][0] >= current_turn && live.is_some() => {
                            let (status, below) = live.take().unwrap();
                            preview = below;
                            TurnState::Running(status)
                        }
                        end => TurnState::Ended(end.map(|at| &self.entries[at].item)),
                    });
                    let summary = folded_summary(runs[run].iter().map(|&member| &self.entries[member].item), state, width);
                    Cow::Owned([Some(summary), preview].into_iter().flatten().collect::<Vec<_>>())
                }
                // "turn" folds the answer's thinking too: the live preview showed it as it streamed, ctrl+o shows it whole.
                None if turn && !expanded => match &self.entries[index].item {
                    Item::Assistant { thinking: reasoning, .. } if !reasoning.trim().is_empty() => {
                        let lines = self.entries[index].lines(width, expanded, thinking, self.settings.inline_diffs, &self.cwd);
                        // Thinking rows always carry their indent, so the first empty row is the gap before the answer; rewrapping the thinking every frame cost 9 ms at 300 turns.
                        let above = lines.iter().position(Vec::is_empty).map_or(lines.len(), |gap| gap + 1);
                        Cow::Borrowed(&lines[above..])
                    }
                    _ => Cow::Borrowed(self.entries[index].lines(width, expanded, thinking, self.settings.inline_diffs, &self.cwd).as_slice()),
                },
                None => Cow::Borrowed(self.entries[index].lines(width, expanded, thinking, self.settings.inline_diffs, &self.cwd).as_slice()),
            };
            if lines.is_empty() {
                continue;
            }
            if gap {
                if count < needed {
                    chunks.push(vec![Vec::new()]);
                }
                count += 1;
            }
            if count < needed {
                let mut lines = lines.to_vec();
                // Rows are cached, so the running tool's dot pulses in Claude terracotta on every frame.
                if let (Some(started), Some(_)) = (running, spinner) {
                    let pulse = still || ((started.map_or(0, |at| at.elapsed().as_millis()) / 400) % 2) == 0;
                    lines[0][0] = span(CIRCLE, if pulse { CLAUDE } else { DIM });
                    lines[0].extend(running_seconds(started));
                }
                // Drawn here so a changed working_animation setting reaches rows already cached.
                if let Some(since_end) = done_for {
                    lines[0][0] = done_mark(&self.settings.working_animation, since_end);
                }
                chunks.push(lines);
            }
            count += lines.len();
            if is_prompt {
                prompts.push((count - 1, index));
            }
            below = Some(index);
        }
        // Claude Code's 3-line top-left welcome header sits at the top of the transcript and scrolls naturally with it.
        let header = self.welcome_header(width);
        if below.is_some() {
            if count < needed {
                chunks.push(vec![Vec::new()]);
            }
            count += 1;
        }
        if count < needed {
            chunks.push(header.clone());
        }
        count += header.len();
        (chunks.into_iter().rev().flatten().collect(), count, prompts)
    }
}

/// The first lines of a paste shown as a tag, boxed and centered above the editor; empty on a screen too low for it.
fn paste_preview(paste: &str, width: usize, height: usize) -> Vec<Line> {
    let max_lines = PASTE_PREVIEW_LINES.min(height / 4);
    if max_lines == 0 {
        return Vec::new();
    }
    let total = paste.lines().count();
    // One hidden line would cost the same row as its "… more" note.
    let shown = if total > max_lines + 1 { max_lines } else { total };
    let mut rows: Vec<Line> = Vec::new();
    for line in paste.lines().take(shown) {
        // Cut here so a line of a megabyte is not measured on every frame.
        let start: String = line.chars().filter(|c| *c == '\t' || !c.is_control()).take(width).collect();
        rows.push(vec![span(start, PLAIN)]);
    }
    if total > shown {
        rows.push(vec![span(format!("… {} more lines", total - shown), DIM)]);
    }
    let key = SYSTEM.bold();
    let hint = vec![span("╰─ ", PROMPT_BORDER), span("paste again", key), span(" or ", DIM), span("double-click", key), span(" the tag to expand ", DIM)];
    // Widens the box to its hint: `framed` adds two spaces and two borders, the hint a closing "─╯".
    let border = render::width("╯");
    let pad = (line_width(&hint) - 2).saturating_sub(line_width(&rows[0]));
    rows[0].push(span(" ".repeat(pad), PLAIN));
    let mut boxed = framed(rows, width);
    let rest = line_width(&boxed[0]).saturating_sub(line_width(&hint) + border);
    *boxed.last_mut().unwrap() = [hint, vec![span(format!("{}{}╯", " ".repeat(rest % border), render::rule(rest)), PROMPT_BORDER)]].concat();
    boxed.into_iter().map(|row| overlay_center(&Line::new(), row, width)).collect()
}

pub(super) const TODO_ROWS: usize = 5;
pub(super) const PINNED_PROMPT_ROWS: usize = 3;

/// Draws a prompt over the top transcript rows, cut to three rows with "…".
pub(super) fn pin_prompt(rows: &mut [Line], prompt: &[Line], width: usize) {
    let pinned = PINNED_PROMPT_ROWS.min(rows.len()).min(prompt.len());
    for index in 0..pinned {
        let mut row = prompt[index].clone();
        if index + 1 == pinned && prompt.len() > pinned {
            row.pop();
            row.push(span("…", PLAIN));
            row = band(truncate(&row, width), width);
        }
        rows[index] = row;
    }
}

/// `row` padded to `width` and set on the prompt background; its last span is the padding.
pub(super) fn band(mut row: Line, width: usize) -> Line {
    row.push(span(" ".repeat(width.saturating_sub(line_width(&row))), PLAIN));
    for span in &mut row {
        span.style.bg = Some(PROMPT_BG);
    }
    row
}

/// The widget above the editor: up to five tasks from the first open one, gone once nothing is open.
pub(super) fn todo_lines(todos: &Todos) -> Vec<Line> {
    if !todos.has_open() {
        return Vec::new();
    }
    let tasks: Vec<_> = todos.visible().skip_while(|t| t.status == Status::Completed).collect();
    let mut lines = vec![Vec::new()];
    for task in tasks.iter().take(TODO_ROWS) {
        let text = match (task.status, &task.active_form) {
            (Status::InProgress, Some(form)) => form,
            _ => &task.subject,
        };
        lines.push(todo_spans(task.status, text));
    }
    if tasks.len() > TODO_ROWS {
        lines.push(vec![span(format!("  +{} more, /todos", tasks.len() - TODO_ROWS), DIM)]);
    }
    lines
}

/// pj's position-only scrollbar for `visible` rows of a `total`-line transcript scrolled `scroll` lines up from the end.
/// Empty when everything fits.
pub(super) fn scrollbar(total: usize, visible: usize, scroll: usize) -> Vec<&'static str> {
    if visible == 0 || total <= visible {
        return Vec::new();
    }
    let thumb = scrollbar_thumb(total, visible, scroll);
    (0..visible)
        .map(|row| match row {
            _ if !thumb.contains(&row) => " ",
            _ if thumb.len() == 1 => "•",
            _ if row == thumb.start => "╷",
            _ if row + 1 == thumb.end => "╵",
            _ => "│",
        })
        .collect()
}

/// Swaps the thumb glyph `scrollbar` left at the end of `row` for a half block.
/// The heavy line ┃ is one point wider than │ in JetBrains Mono at 13 pt, which reads as a brighter color.
fn thicken_scrollbar(row: &mut Line) {
    let Some(bar) = row.last_mut() else { return };
    let thick = match bar.text.chars().last() {
        Some('╷') => '▗',
        Some('│' | '•') => '▐',
        Some('╵') => '▝',
        _ => return,
    };
    bar.text.pop();
    bar.text.push(thick);
}

/// Rows of the bar its thumb covers. It always leaves a row free to move into.
pub(super) fn scrollbar_thumb(total: usize, visible: usize, scroll: usize) -> Range<usize> {
    let size = (visible * visible).div_ceil(total).clamp(1, (visible - 1).max(1));
    let max_scroll = total - visible;
    let top = (max_scroll - scroll.min(max_scroll)) * (visible - size) / max_scroll;
    top..top + size
}

/// The scroll that draws the thumb at row `top` of the bar, or at its last row when `top` is past it.
pub(super) fn scroll_at_thumb(total: usize, visible: usize, top: usize) -> usize {
    let room = visible - scrollbar_thumb(total, visible, 0).len();
    let max_scroll = total - visible;
    max_scroll - (top.min(room) * max_scroll).div_ceil(room)
}

/// A project server's entry wrapped to `width` and cut to 6 rows; true when cut.
pub(super) fn mcp_entry(entry: &str, width: usize) -> (Vec<Line>, bool) {
    const ROWS: usize = 6;
    // A project may place credentials in any argument, URL or environment value.
    if let Ok(serde_json::Value::Object(fields)) = serde_json::from_str(entry)
        && fields.keys().any(|key| !matches!(key.as_str(), "command" | "enabled" | "type"))
    {
        return (wrap(&[span("Review the full configuration in the files above before approving. Arguments and connection details are hidden.", WARN)], width, &Vec::new()), true);
    }
    let mut lines = wrap(&[span(entry, WARN)], width, &vec![span("  ", PLAIN)]);
    let cut = lines.len() > ROWS;
    if cut {
        lines.truncate(ROWS - 1);
        lines.push(vec![span("  … cut here, read the rest in .mcp.json or .agents/mcp.json", MUTED)]);
    }
    (lines, cut)
}

/// Pads between `left` and `right` so `right` ends at the last column.
pub(super) fn spread(left: Line, right: Line, width: usize) -> Line {
    let gap = width.saturating_sub(line_width(&left) + line_width(&right)).max(1);
    [left, vec![span(" ".repeat(gap), PLAIN)], right].concat()
}

pub(super) fn jump_pill() -> String {
    format!(" ↓ Jump to latest message · {ALT}+Down ")
}

/// `~/Developer/adescom/web` becomes `~/Dev/ade/web`: every folder but the last cut to 3 characters.
pub(super) fn short_path(path: &str) -> String {
    let mut parts: Vec<String> = path.split('/').map(String::from).collect();
    let last = parts.len() - 1;
    for part in &mut parts[..last] {
        *part = part.chars().take(3).collect();
    }
    parts.join("/")
}

pub(super) fn context_lines(split: agent::context::PerPart, instructions: &[(String, u64)], window: u64, session: Usage, last: Usage) -> Vec<Line> {
    let used: u64 = split.iter().sum();
    let percent = |part: u64, of: u64| format!("{}%", (part * 100).checked_div(of).unwrap_or(0));
    let mut lines = vec![vec![span("Context ", TOOL_NAME), span(format!("{} of {} ({})", tokens(used), tokens(window), percent(used, window)), PLAIN)]];
    for (name, part) in agent::context::PARTS.iter().zip(split) {
        lines.push(vec![span(format!("  {name:<16}"), MUTED), span(format!("{:>7} {:>5}", tokens(part), percent(part, used)), PLAIN)]);
    }
    let sources = instructions.iter().map(|(source, part)| vec![span(format!("    {:>7}  ", tokens(*part)), MUTED), span(source.clone(), TOOL_ARGS)]);
    // Under the "System prompt" row, the first after the header.
    lines.splice(2..2, sources);
    lines.push(vec![span(format!("  {:<16}{:>7} {:>7} {:>5}", "Cache", "read", "write", "hit"), MUTED)]);
    for (name, usage) in [("Session", session), ("Last request", last)] {
        let hit = percent(usage.cache_read, usage.input + usage.cache_read + usage.cache_write);
        lines.push(vec![span(format!("  {name:<16}"), MUTED), span(format!("{:>7} {:>7} {:>5}", tokens(usage.cache_read), tokens(usage.cache_write), hit), PLAIN)]);
    }
    lines
}

pub(super) fn hotkeys_lines(keymap: &keybindings::Keymap) -> Vec<Line> {
    let custom = keymap.overrides_summary();
    let key_width = HOTKEYS.iter().flat_map(|(_, keys)| keys.iter().map(|(key, _)| key.len())).chain(custom.iter().map(|(key, _)| key.len())).max().unwrap_or(0);
    let mut lines = vec![vec![span("ℹ", SYSTEM), span(" ", PLAIN), span("hotkeys", SYSTEM)]];
    if keymap.has_overrides() {
        lines.push(vec![span("  Custom (~/.agents/keybindings.json)", TOOL_NAME.bold())]);
        for (key, action) in &custom {
            lines.push(vec![span(format!("    {key:key_width$}   "), TOOL_NAME), span(action, TOOL_ARGS)]);
        }
    }
    for (group, keys) in HOTKEYS {
        lines.push(vec![span(format!("  {group}"), TOOL_NAME.bold())]);
        for (key, action) in keys {
            lines.push(vec![span(format!("    {key:key_width$}   "), TOOL_NAME), span(*action, TOOL_ARGS)]);
        }
    }
    lines
}

/// The id until the model lists load, then the catalog name with its version: "opus 5.5".
pub(super) fn model_name(catalog: &[Model], id: &str) -> String {
    catalog.iter().find(|model| model.id == id).map_or(id.to_string(), models::short_name)
}

/// A phase row in the workflow progress view: "3 agents · 2 done · 1 running".
pub(super) fn step_counts(steps: &[workflow::Step]) -> String {
    let mut parts = vec![format!("{} {}", steps.len(), if steps.len() == 1 { "agent" } else { "agents" })];
    for status in [StepStatus::Running, StepStatus::Queued, StepStatus::Done, StepStatus::Cached, StepStatus::Failed] {
        let count = steps.iter().filter(|step| step.status == status).count();
        if count > 0 {
            parts.push(format!("{count} {}", status.word()));
        }
    }
    parts.join(" · ")
}

/// An agent row in a workflow phase: its label, then status, attempt and work done.
pub(super) fn step_row(step: &workflow::Step) -> (String, String) {
    let mut right = step.status.word().to_string();
    if step.attempt > 1 {
        right.push_str(&format!(" · attempt {}", step.attempt));
    }
    if let Some(run) = &step.run {
        let elapsed = duration(run.elapsed());
        let state = run.state.lock().unwrap();
        right.push_str(&format!(" · {elapsed} · {} tools", state.tool_calls));
        if state.usage.output > 0 {
            right.push_str(&format!(" · ↓ {} tokens", usage::tokens(state.usage.output)));
        }
    }
    (step.label.clone(), right)
}

/// /tasks, as in Claude Code, with shells, local agents, started sessions and scheduled jobs on separate tabs, each row with its status.
#[allow(clippy::too_many_arguments)]
pub(super) fn tasks_panel(
    terminals: &[Arc<Terminal>],
    runs: &[Arc<Run>],
    sessions: &[Peer],
    jobs: &[crate::tools::cron::Job],
    catalog: &[Model],
    shown_tab: TaskTab,
    selected: usize,
    columns: usize,
) -> Vec<Line> {
    let active_shells = terminals.iter().filter(|t| t.status() == TerminalStatus::Running).count();
    let active_agents = runs.iter().filter(|run| run.is_running()).count();
    let working_sessions = sessions.iter().filter(|peer| peer.busy).count();
    let mut counts = Vec::new();
    if active_shells > 0 {
        counts.push(format!("{active_shells} active {}", if active_shells == 1 { "shell" } else { "shells" }));
    }
    if active_agents > 0 {
        counts.push(format!("{active_agents} active {}", if active_agents == 1 { "agent" } else { "agents" }));
    }
    if working_sessions > 0 {
        counts.push(format!("{working_sessions} working {}", if working_sessions == 1 { "session" } else { "sessions" }));
    }
    let summary = if counts.is_empty() { "nothing running".to_string() } else { counts.join(" · ") };
    let tab = |label: String, this: TaskTab| if this == shown_tab { span(format!(" {label} "), ACTIVE_TAB) } else { span(label, MUTED) };
    let mut header = vec![
        span("  Background", BRIGHT.bold()),
        span("  ", PLAIN),
        tab(format!("Shells {}", terminals.len()), TaskTab::Shells),
        span("  ", PLAIN),
        tab(format!("Agents {}", runs.len()), TaskTab::Agents),
    ];
    if !sessions.is_empty() || shown_tab == TaskTab::Sessions {
        header.extend([span("  ", PLAIN), tab(format!("Sessions {}", sessions.len()), TaskTab::Sessions)]);
    }
    if !jobs.is_empty() || shown_tab == TaskTab::Scheduled {
        header.extend([span("  ", PLAIN), tab(format!("Scheduled {}", jobs.len()), TaskTab::Scheduled)]);
    }
    // Cards are files any process of this user writes, so their text could carry escape codes.
    let printable = |text: &str| -> String { text.chars().filter(|c| !c.is_control()).collect() };
    let session_names: Vec<String> = sessions.iter().map(|peer| printable(if peer.title.is_empty() { &peer.session } else { &peer.title })).collect();
    let names: Vec<&str> = match shown_tab {
        TaskTab::Shells => terminals.iter().map(|t| t.title.as_str()).collect(),
        TaskTab::Agents => runs.iter().map(|run| run.label.as_str()).collect(),
        TaskTab::Sessions => session_names.iter().map(String::as_str).collect(),
        TaskTab::Scheduled => jobs.iter().map(|job| job.id.as_str()).collect(),
    };
    let name_width = names.iter().map(|name| width(name)).max().unwrap_or(0).min(TASK_NAME_WIDTH);
    let name = |text: &str, index: usize, running: bool| {
        let style = if index == selected {
            BRIGHT.bold()
        } else if running {
            PLAIN
        } else {
            MUTED
        };
        let cell = truncate(&vec![span(text, style)], name_width);
        let gap = name_width - line_width(&cell) + 3;
        [cell, vec![span(" ".repeat(gap), PLAIN)]].concat()
    };
    let mut rows: Vec<Line> = Vec::new();
    match shown_tab {
        TaskTab::Shells => {
            for (index, terminal) in terminals.iter().enumerate() {
                let status = terminal.status();
                let mut row = vec![status_mark(status.as_str())];
                row.extend(name(&terminal.title, index, status == TerminalStatus::Running));
                row.push(span(status.as_str(), DIM));
                rows.push(row);
            }
        }
        TaskTab::Sessions => {
            for (index, peer) in sessions.iter().enumerate() {
                let status = if peer.busy { "working" } else { "idle" };
                let mut row = vec![status_mark(if peer.busy { "running" } else { status })];
                row.extend(name(&session_names[index], index, peer.busy));
                row.push(span(format!("{status} · {}", printable(&peer.cwd)), DIM));
                rows.push(row);
            }
        }
        TaskTab::Scheduled => {
            for (index, job) in jobs.iter().enumerate() {
                let mut row = vec![status_mark("waiting")];
                row.extend(name(&job.id, index, true));
                row.push(span(format!("{} · {}", job.when(), printable(&job.prompt.replace('\n', " "))), DIM));
                rows.push(row);
            }
        }
        TaskTab::Agents => {
            for (index, run) in runs.iter().enumerate() {
                let state = run.state.lock().unwrap();
                let (status, mark) = match state.result {
                    None if state.last_tool.is_empty() => ("running".to_string(), status_mark("running")),
                    None => (format!("running {}", state.last_tool), status_mark("running")),
                    Some(Ok(_)) => ("done".to_string(), status_mark("done")),
                    Some(Err(_)) => ("failed".to_string(), status_mark("failed")),
                };
                let mut row = vec![mark];
                row.extend(name(&run.label, index, state.result.is_none()));
                let model = if run.launch.script { String::new() } else { format!(" · {} {}", model_name(catalog, &run.model), run.thinking) };
                row.push(span(format!("{status} · {} tools{model}", state.tool_calls), DIM));
                rows.push(row);
            }
        }
    }
    let mut lines = vec![vec![span("─".repeat(columns), PROMPT_BORDER)], header, vec![span(format!("  {summary}"), MUTED)], Vec::new()];
    if rows.is_empty() {
        let empty = match shown_tab {
            TaskTab::Shells => "    No shells yet.",
            TaskTab::Agents => "    No agents yet.",
            TaskTab::Sessions => "    No started sessions run.",
            TaskTab::Scheduled => "    Nothing scheduled.",
        };
        lines.push(vec![span(empty, MUTED)]);
    }
    let shown = PANEL_ROWS + 3;
    let first = (selected + 1).saturating_sub(shown);
    for (index, row) in rows.iter().enumerate().skip(first).take(shown) {
        let marker = if index == selected { span("  → ", OK) } else { span("    ", PLAIN) };
        let mut line = vec![marker];
        line.extend(row.iter().cloned());
        lines.push(truncate(&line, columns));
    }
    if rows.len() > shown {
        lines.extend([Vec::new(), vec![span(format!("    {}/{}", selected + 1, rows.len()), DIM)]]);
    }
    let hint = match shown_tab {
        TaskTab::Sessions => "enter to view (/back returns) · x to stop",
        TaskTab::Scheduled => "x to cancel",
        _ => "enter to view · x to stop",
    };
    lines.extend([Vec::new(), vec![span(format!("  ↑/↓ to select · tab to switch · {hint} · esc to close"), MUTED.italic())]]);
    lines
}

/// A distinct glyph per state, so it reads without color too.
fn status_mark(status: &str) -> Span {
    match status {
        "running" => span("● ", SYSTEM),
        "done" => span("✓ ", OK),
        "failed" => span("✗ ", ERROR),
        _ => span("■ ", WARN),
    }
}

/// One frame of the token counter: a quarter of the gap, at least 1, so a jump plays as a quick count.
pub(super) fn count_toward(shown: u64, target: u64) -> u64 {
    if shown >= target {
        return target;
    }
    shown + ((target - shown) / 4).max(1)
}

pub(super) fn duration(d: Duration) -> String {
    let secs = d.as_secs();
    match (secs / 3600, secs / 60 % 60, secs % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m {s}s"),
        (h, m, s) => format!("{h}h {m}m {s}s"),
    }
}

/// Claude Code's "Permission needed" dialog: top rule, question, command/detail, numbered options with `→`.
pub(super) fn permission_lines(request: &Request, selected: usize, note: Option<&Editor>, width: usize) -> Dialog {
    let title = vec![span("  ", PLAIN), span(request.kind.label(), PERMISSION.bold())];
    let always = request.kind.always();
    let mut lines = vec![vec![span("─".repeat(width), PERMISSION)], spread(title, vec![span("Permission needed  ", MUTED)], width), Vec::new()];
    lines.extend(wrap(&[span(request.question, BRIGHT.bold())], width, &vec![span("  ", PLAIN)]));
    lines.push(Vec::new());
    let body = lines.len();
    // The last two columns are kept for a gap and the scrollbar.
    let detail_width = width.saturating_sub(2);
    let fields = tool_fields(request);
    for row in fields.iter().flatten() {
        lines.extend(wrap(row, detail_width, &vec![span("    ", PLAIN)]));
    }
    let detail = if fields.is_some() { "" } else { request.detail.as_str() };
    let prefix = if request.kind == Kind::Command { crate::process::Shell::active().prompt() } else { "" };
    for (index, line) in detail.lines().enumerate() {
        let lead = if index == 0 { prefix } else { "  " };
        let style = if request.kind == Kind::Edit && index > 0 {
            if line.starts_with('+') {
                OK.on(22)
            } else if line.starts_with('-') {
                ERROR.on(52)
            } else if line.starts_with("@@") || line.starts_with('…') {
                MUTED
            } else {
                TOOL_ARGS
            }
        } else {
            BRIGHT
        };
        lines.extend(wrap(&[span(format!("{lead}{line}"), style)], detail_width, &vec![span("  ", PLAIN)]));
    }
    let body = body..lines.len();
    lines.push(Vec::new());
    let mut choices = Vec::new();
    for (index, option) in ["Yes", always, "No", "No, and tell the agent what to do instead"].iter().enumerate() {
        let (marker, style) = if index == selected { ("→ ", BRIGHT.bold()) } else { ("  ", PLAIN) };
        let lead = vec![span("  ", PLAIN), span(marker, OK), span(format!("{}. ", index + 1), style)];
        let start = lines.len();
        lines.extend(list::hang(lead, &vec![span(*option, style)], width));
        choices.push(start..lines.len());
        if let Some(note) = note.filter(|_| index == selected) {
            let label = if index == 3 { "What should the agent do instead?" } else { "Note for the agent:" };
            lines.push(vec![span(format!("       {label}"), MUTED)]);
            lines.extend(note.document_rows(width.saturating_sub(7), 6).into_iter().map(|row| [vec![span("       ", PLAIN)], row].concat()));
        }
    }
    lines.push(Vec::new());
    let hints = if note.is_some() { "enter to send · esc to go back" } else { "↑/↓ to navigate · enter to confirm · tab to add note · 1-4 to pick · esc to deny" };
    lines.extend(list::hints(hints, width));
    Dialog { lines, body, focus: 0..0, choices }
}

fn scroll_note(scroll: PanelScroll) -> String {
    let mut parts = Vec::new();
    if scroll.offset > 0 {
        parts.push(format!("↑ {}", scroll.offset));
    }
    if scroll.offset < scroll.max {
        parts.push(format!("↓ {}", scroll.max - scroll.offset));
    }
    format!("  {} more rows · pgup/pgdn or wheel to scroll", parts.join(" · "))
}

/// A `tool {json}` detail as a row per field. None for a detail that is not one: a Bash command must show exactly as it runs.
fn tool_fields(request: &Request) -> Option<Vec<Line>> {
    if !["subagent:", "mcp:", "plugin:", "delegate:", "session:", "worktree:"].iter().any(|kind| request.grant.starts_with(kind)) {
        return None;
    }
    let (tool, input) = request.detail.split_at(request.detail.find('{')?);
    let input: Value = serde_json::from_str(input).ok()?;
    let mut rows = Vec::new();
    if !tool.is_empty() {
        rows.push(vec![span(tool.trim_end(), BRIGHT.bold())]);
    }
    push_fields(&mut rows, &input, 0);
    Some(rows)
}

/// Only names are colored, so a text with `url: x` in it does not pass for a field.
fn push_fields(rows: &mut Vec<Line>, value: &Value, depth: usize) {
    let fields: Vec<(String, &Value)> = match value {
        Value::Object(fields) => fields.iter().map(|(name, value)| (format!("{name}:"), value)).collect(),
        Value::Array(items) => items.iter().map(|value| ("-".to_string(), value)).collect(),
        _ => return,
    };
    for (name, value) in fields {
        let mut row = vec![span("  ".repeat(depth), PLAIN), span(name, SYSTEM)];
        let text = match value {
            Value::Object(_) | Value::Array(_) => {
                rows.push(row);
                push_fields(rows, value, depth + 1);
                continue;
            }
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        if text.lines().count() < 2 {
            row.push(span(format!(" {text}"), BRIGHT));
            rows.push(row);
            continue;
        }
        rows.push(row);
        rows.extend(text.lines().map(|line| vec![span("  ".repeat(depth + 1), PLAIN), span(line, BRIGHT)]));
    }
}

/// `<TITLE>_PLAN.md` from the plan's first `# ` heading: letters and digits upper-cased, runs of anything else become one `_`.
pub(super) fn plan_file_name(plan: &str) -> String {
    let title = plan.lines().find_map(|line| line.strip_prefix("# ")).unwrap_or_default();
    let mut name = String::new();
    for word in title.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()) {
        name.push_str(&word.to_uppercase());
        name.push('_');
    }
    format!("{name}PLAN.md")
}

pub(super) fn plan_lines(selected: usize, width: usize) -> Vec<Line> {
    let mut lines = vec![vec![span("─".repeat(width), PLAN_MODE)], vec![span("  ", PLAIN), span("Plan ready · Choose one", PLAN_MODE.bold())], Vec::new()];
    for (index, option) in PLAN_OPTIONS.iter().enumerate() {
        let label = format!("{}. {option}", index + 1);
        lines.push(if index == selected { vec![span("  ", PLAIN), span("→ ", OK), span(label, BRIGHT.bold())] } else { vec![span(format!("    {label}"), PLAIN)] });
    }
    lines.push(Vec::new());
    lines.extend(list::hints("↑/↓ to navigate · enter to confirm · 1-3 to pick · esc to keep planning", width));
    lines
}

/// fx's session age: 45s, 3m, 5h, 2d.
pub(super) fn age(time: SystemTime) -> String {
    let secs = time.elapsed().map_or(0, |d| d.as_secs());
    match secs {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

impl App {
    /// The picture behind the `[Image #n]` or `[Video #n]` tag at the editor's cursor.
    fn composer_preview(&self) -> Option<(thumbnails::ThumbnailAsset, String)> {
        let tag = self.editor.tag_at_cursor()?;
        let asset = match tag.strip_prefix("[Image #").and_then(|rest| rest.strip_suffix(']')) {
            Some(number) => {
                let block = self.images.get(number.parse::<usize>().ok()?.checked_sub(1)?)?;
                let asset = thumbnails::asset_from_block(0, block[DROPPED_PATH].as_str().map(PathBuf::from), block);
                thumbnails::ThumbnailAsset { id: thumbnails::content_id(asset.png_base64.as_deref()?), ..asset }
            }
            None => self.video_frames.get(self.editor.pasted(tag)?)?.clone(),
        };
        let png_base64 = asset.png_base64.clone()?;
        Some((asset, png_base64))
    }

    /// `label` shimmering beside the working animation since `started`, or still when a terminal needs that.
    fn status_line(&self, label: &str, started: Instant) -> Line {
        let animation = &self.settings.working_animation;
        if self.reduced_motion() { still_line(label, animation) } else { shimmer_line(label, (started.elapsed().as_millis() / 80) as usize, animation) }
    }

    /// While working: the status line for `label`, and its `12s · ↓ 3k tokens`.
    fn live_status(&self, label: &str) -> Option<(Line, String)> {
        let started = self.working?;
        // Without the margin the line leads with, so the status lines up with the transcript.
        let status = self.status_line(label, started).split_off(1);
        Some((status, format!("{} · ↓ {} tokens", duration(started.elapsed()), tokens(self.shown_output))))
    }

    /// The one row under "turn"'s live status, as in Claude Code: `└ Bash cargo test · <its last progress>`, or the
    /// thinking still streaming; None while nothing runs, as when the answer streams.
    fn live_preview(&self, width: usize) -> Option<Line> {
        let last = self.entries.last().map(|e| &e.item);
        let now = match last {
            Some(Item::Tool { name, input, result: None, .. }) => format!("{name} {}", tool_args(name, input, &self.cwd)),
            Some(Item::Assistant { text, thinking }) if text.is_empty() => thinking.lines().map(|line| line.trim().trim_matches('*')).find(|line| !line.is_empty())?.to_string(),
            _ => return None,
        };
        let mut row = vec![span("  ⎿ ", MUTED), span(now, MUTED)];
        if let Some(Item::Tool { progress: Some(progress), .. }) = last {
            row.push(span(format!(" · {progress}"), DIM));
        }
        Some(truncate(&row, width))
    }
}

/// Thinking only while reasoning streams, before the answer text or a tool call starts.
pub(super) fn working_label(last: Option<&Item>) -> &'static str {
    match last {
        Some(Item::Assistant { text, thinking }) if text.is_empty() && !thinking.is_empty() => THINKING,
        _ => WORKING,
    }
}

/// `tick` counts 80 ms steps; `animation` is one of WORKING_ANIMATIONS.
/// `"flower"` matches Claude Code's signature terracotta pulsing asterisk and warm peach shimmer wave.
pub(super) fn shimmer_line(label: &str, tick: usize, animation: &str) -> Line {
    let label_with_dots = with_dots(label, animation);
    let len = label_with_dots.chars().count();
    let head = (tick % (len + 10)) as isize - 3;
    let level = |column: usize| match (column as isize - head).unsigned_abs() {
        distance @ 0..=2 => 255 - 4 * distance as u8,
        _ => 245,
    };
    let mut line = vec![span(" ", PLAIN)];
    line.extend(working_mark(animation, tick, head));
    line.push(span(" ", PLAIN));
    for (index, letter) in label_with_dots.chars().enumerate() {
        let style = if animation == "rainbow" {
            Style::rgb(pastel(tick * 6 + index * 28 + 28))
        } else if animation == "flower" {
            if (index as isize - head).unsigned_abs() <= 1 { CLAUDE_SHIMMER } else { CLAUDE }
        } else {
            Style::fg(level(index + 2))
        };
        line.push(span(letter.to_string(), style));
    }
    line
}

/// `shimmer_line` for reduced motion: the glyph the animation rests on in a done row, and a steady label.
pub(super) fn still_line(label: &str, animation: &str) -> Line {
    vec![span(" ", PLAIN), done_mark(animation, DONE_FLASH), span(" ", PLAIN), span(with_dots(label, animation), MUTED)]
}

fn with_dots(label: &str, animation: &str) -> String {
    if animation == "flower" && !label.ends_with('…') { format!("{label}…") } else { label.to_string() }
}

/// The glyphs before the working label; `head` is where the shimmer band is, which lights the star.
fn working_mark(animation: &str, tick: usize, head: isize) -> Vec<Span> {
    if animation == "flower" {
        const FLOWER: [&str; 12] = ["·", "✢", "✳", "✶", "✻", "✽", "✽", "✻", "✶", "✳", "✢", "·"];
        let glyph = FLOWER[tick * 80 / 120 % FLOWER.len()];
        return vec![span(glyph, CLAUDE)];
    }
    if let Some((frames, frame_ms, _)) = frames(animation) {
        let (glyph, gray) = frames[tick * 80 / frame_ms % frames.len()];
        return vec![span(glyph, Style::fg(gray))];
    }
    match animation {
        // OpenCode's scanner: a lit cell bounces across six with a two-cell fading trail.
        "scanner" => {
            const CELLS: usize = 6;
            let step = tick * 80 / 90 % (2 * CELLS - 2);
            let (at, forward) = if step < CELLS { (step, true) } else { (2 * CELLS - 2 - step, false) };
            (0..CELLS)
                .map(|cell| {
                    let behind = if forward { at as isize - cell as isize } else { cell as isize - at as isize };
                    match behind {
                        0 => span("■", Style::fg(255)),
                        1 => span("■", Style::fg(249)),
                        2 => span("■", Style::fg(244)),
                        _ => span("·", Style::fg(239)),
                    }
                })
                .collect()
        }
        "equalizer" => (0..3)
            .map(|bar| {
                let height = (((tick as f32 * 0.35 + bar as f32 * 1.9).sin() + 1.0) / 2.0 * 7.0).round() as usize;
                span(["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"][height], Style::fg(241 + 2 * height as u8))
            })
            .collect(),
        "rainbow" => vec![span(["✦", "✧", "✦", "✶"][tick / 4 % 4], Style::rgb(pastel(tick * 6)))],
        // The star is lit only while the shimmer band passes over it.
        _ => vec![match head.unsigned_abs() {
            distance @ 0..=2 => span("✦", Style::fg(255 - 4 * distance as u8)),
            _ => span("✧", DIM),
        }],
    }
}

/// A light color at `degrees` around the hue wheel, for the rainbow animation.
pub(super) fn pastel(degrees: usize) -> u32 {
    let sector = (degrees % 360) as f32 / 60.0;
    let rising = 1.0 - (sector % 2.0 - 1.0).abs();
    let (r, g, b) = match sector as u32 {
        0 => (1.0, rising, 0.0),
        1 => (rising, 1.0, 0.0),
        2 => (0.0, 1.0, rising),
        3 => (0.0, rising, 1.0),
        4 => (rising, 0.0, 1.0),
        _ => (1.0, 0.0, rising),
    };
    let channel = |c: f32| (150.0 + 105.0 * c) as u32;
    channel(r) << 16 | channel(g) << 8 | channel(b)
}

/// The done row's glyph: bright as the turn ends, then fading to its resting gray within DONE_FLASH. The star only rests.
pub(super) fn done_mark(animation: &str, since_end: Duration) -> Span {
    let [opening, resting] = match animation {
        "scanner" => ["■", "■"],
        "equalizer" => ["█", "▅"],
        "rainbow" => ["✦", "✦"],
        _ => match frames(animation) {
            Some((_, _, done)) => done,
            None => return span("✧", DIM),
        },
    };
    match since_end.as_millis() / 100 {
        0 => span(opening, if animation == "flower" { CLAUDE_SHIMMER } else { BRIGHT }),
        1 => span(resting, if animation == "flower" { CLAUDE } else { BRIGHT }),
        2 => span(resting, if animation == "flower" { CLAUDE } else { Style::fg(252) }),
        3 => span(resting, Style::fg(248)),
        _ => span(resting, MUTED),
    }
}

type Frames = (&'static [(&'static str, u8)], usize, [&'static str; 2]);

/// An animation's working frames as (glyph, 256-color gray), the ms each one shows, and the done row's opening and resting glyphs.
fn frames(animation: &str) -> Option<Frames> {
    Some(match animation {
        // Claude Code's star growing and turning.
        "flower" => (&[("·", 243), ("✢", 246), ("✳", 249), ("✶", 252), ("✻", 255), ("✽", 255), ("✻", 253), ("✶", 250), ("✳", 247), ("✢", 245)], 120, ["✽", "✻"]),
        "braille" => (&[("⠋", 255), ("⠙", 255), ("⠹", 255), ("⠸", 255), ("⠼", 255), ("⠴", 255), ("⠦", 255), ("⠧", 255), ("⠇", 255), ("⠏", 255)], 80, ["⣿", "⠿"]),
        "fill" => {
            (&[("⡀", 241), ("⣀", 243), ("⣄", 245), ("⣤", 247), ("⣦", 249), ("⣶", 251), ("⣷", 253), ("⣿", 255), ("⣷", 253), ("⣶", 251), ("⣦", 249), ("⣤", 247), ("⣄", 245), ("⣀", 243)], 90, ["⣿", "⣿"])
        }
        "radar" => (&[("·", 242), ("◦", 245), ("○", 248), ("◎", 250), ("◉", 253), ("●", 255), ("◉", 253), ("◎", 250), ("○", 248), ("◦", 245)], 110, ["◉", "●"]),
        "arc" => (&[("◜", 255), ("◝", 254), ("◞", 251), ("◟", 248), ("◜", 246), ("◝", 248), ("◞", 251), ("◟", 254)], 100, ["○", "●"]),
        "diamond" => (&[("⋄", 242), ("◇", 245), ("◇", 247), ("◈", 250), ("◈", 252), ("◆", 255), ("◆", 255), ("◈", 252), ("◈", 250), ("◇", 246)], 110, ["◈", "◆"]),
        _ => return None,
    })
}

pub(super) fn recording_line(elapsed: Duration) -> Line {
    let seconds = elapsed.as_secs();
    vec![span(" ●", ERROR), span(format!(" {}:{:02}", seconds / 60, seconds % 60), BRIGHT), span("  Enter to transcribe · Esc to cancel", DIM)]
}
