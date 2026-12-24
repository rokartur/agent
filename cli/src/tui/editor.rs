use super::hidden::steps;
use super::render::{CURSOR, Line, PLAIN, Style, drawn_width, select, span, split_link, width as display_width};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::ops::Range;

const PROMPT: Style = Style::rgb(0x58a6ff).bold();
const SHELL_PROMPT: Style = Style::rgb(0xff5fb4).bold();
/// Zero-width non-joiner and joiner.
const JOINERS: [char; 2] = ['\u{200C}', '\u{200D}'];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VimMode {
    #[default]
    Insert,
    Normal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimAction {
    Handled,
    Submit,
    Passthrough,
}

#[derive(Default)]
struct VimState {
    mode: VimMode,
    pending: Option<char>,
}

/// Multi-line prompt editor. `col` counts chars, not bytes.
#[derive(Default)]
pub struct Editor {
    lines: Vec<String>,
    document: bool,
    row: usize,
    col: usize,
    history: Vec<String>,
    history_pos: Option<usize>,
    undo: Vec<(Vec<String>, usize, usize)>,
    /// Cursor after the last typed character, so a run of typing undoes as one word.
    typing_at: Option<(usize, usize)>,
    /// Long pastes and dropped videos as `(tag, text)`: `take` puts the text where the tag is.
    pastes: Vec<(String, String)>,
    /// Killed text ring for Ctrl+Y yank and Alt+Y yank-pop (newest last).
    kill_ring: Vec<String>,
    /// `(start_row, start_col, char_len, ring_index)` of the immediately preceding yank.
    last_yank: Option<(usize, usize, usize, usize)>,
    /// Dim next-prompt suggestion shown when the editor is empty (Tab / Right accepts, Esc dismisses).
    ghost: Option<String>,
    vim: VimState,
    /// How often the whole text was replaced or an edit undone, which tells one draft from the next.
    pub drafts: u64,
}

const PASTE_LINES: usize = 3;

fn is_tag(text: &str) -> bool {
    text.starts_with("[Image #") || text.starts_with("[Pasted text #") || text.starts_with("[Video #")
}

/// Whether `key` types its character rather than being a shortcut.
pub fn types_text(key: &KeyEvent) -> bool {
    let KeyCode::Char(ch) = key.code else { return false };
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    // Windows reports AltGr (right alt) as ctrl-alt: AltGr-a types `ą` on the Polish layout, AltGr-q `@` on the German.
    let alt_gr = ctrl && key.modifiers.contains(KeyModifiers::ALT) && !ch.is_ascii_alphabetic();
    !key.modifiers.contains(KeyModifiers::SUPER) && (!ctrl || alt_gr)
}

/// Where a cursor position `(line, col)` lands on screen.
#[derive(Clone, Copy)]
struct Spot {
    line: usize,
    col: usize,
    x: usize,
    row: usize,
}

impl Editor {
    pub fn new() -> Editor {
        Editor { lines: vec![String::new()], ..Default::default() }
    }

    /// An empty editor whose Up arrow starts from `history`, oldest first.
    pub fn with_history(history: Vec<String>) -> Editor {
        Editor { history, ..Editor::new() }
    }

    /// Open a document at its first line with an empty undo history.
    pub fn document(text: &str) -> Editor {
        Editor { lines: text.split('\n').map(String::from).collect(), document: true, ..Default::default() }
    }

    pub fn from_text(text: &str) -> Editor {
        let mut editor = Editor::new();
        editor.set(text);
        editor
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// The whole text with a `CURSOR` marker, for a field that shows every line.
    pub fn text_with_cursor(&self) -> String {
        let mut lines = self.lines.clone();
        lines[self.row].insert(self.byte_at(self.col), CURSOR);
        lines.join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.lines.len() == 1 && self.lines[0].is_empty()
    }

    pub fn at_end(&self) -> bool {
        self.row + 1 == self.lines.len() && self.col == self.lines[self.row].chars().count()
    }

    pub fn set_ghost(&mut self, text: Option<String>) {
        self.ghost = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    }

    pub fn ghost(&self) -> Option<&str> {
        self.is_empty().then_some(self.ghost.as_deref()).flatten()
    }

    pub fn accept_ghost(&mut self) -> bool {
        if !self.is_empty() {
            return false;
        }
        let Some(text) = self.ghost.take() else { return false };
        self.insert(&text);
        true
    }

    pub fn vim_mode(&self) -> VimMode {
        self.vim.mode
    }

    pub fn set_vim_mode(&mut self, mode: VimMode) {
        self.vim.mode = mode;
        self.vim.pending = None;
        if mode == VimMode::Normal {
            let len = self.lines[self.row].chars().count();
            if self.col >= len && len > 0 {
                self.col = len - 1;
            }
        }
    }

    /// Handles a key in Vim NORMAL mode. Returns `Submit` on Enter, `Passthrough` on Ctrl/Esc shortcuts.
    pub fn vim_normal_key(&mut self, key: KeyEvent, width: usize) -> VimAction {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let cmd = key.modifiers.contains(KeyModifiers::SUPER);
        if ctrl || alt || cmd || key.code == KeyCode::Esc {
            self.vim.pending = None;
            return VimAction::Passthrough;
        }
        if key.code == KeyCode::Enter {
            self.vim.pending = None;
            return VimAction::Submit;
        }
        let KeyCode::Char(ch) = key.code else {
            self.vim.pending = None;
            match key.code {
                KeyCode::Left => self.left(),
                KeyCode::Right => self.right(),
                KeyCode::Up => self.up(width),
                KeyCode::Down => self.down(width),
                KeyCode::Home => self.home(),
                KeyCode::End => self.end(),
                _ => return VimAction::Passthrough,
            }
            return VimAction::Handled;
        };
        if let Some(op) = self.vim.pending.take() {
            match (op, ch) {
                ('g', 'g') => {
                    self.row = 0;
                    self.col = 0;
                }
                ('d', 'd') => self.delete_current_line(),
                ('c', 'c') => {
                    self.checkpoint();
                    let killed = std::mem::take(&mut self.lines[self.row]);
                    self.push_kill(killed);
                    self.col = 0;
                    self.vim.mode = VimMode::Insert;
                }
                ('y', 'y') => {
                    let line = self.lines[self.row].clone();
                    self.push_kill(line);
                }
                ('d', 'w') => self.delete_word_forward(),
                ('c', 'w') => {
                    self.delete_word_forward();
                    self.vim.mode = VimMode::Insert;
                }
                ('d', '$') => self.kill_to_end(),
                ('c', '$') => {
                    self.kill_to_end();
                    self.vim.mode = VimMode::Insert;
                }
                ('d', '0') => self.kill_to_start(),
                _ => {}
            }
            return VimAction::Handled;
        }
        match ch {
            'h' => self.left(),
            'l' => self.right(),
            'k' => self.up(width),
            'j' => self.down(width),
            'w' => self.word_right(),
            'b' => self.word_left(),
            'e' => {
                self.word_right();
                if self.col > 0 {
                    self.col -= 1;
                }
            }
            '0' => self.home(),
            '^' => {
                let first = self.lines[self.row].chars().take_while(|c| c.is_whitespace()).count();
                self.col = first;
            }
            '$' => self.end(),
            'G' => {
                self.row = self.lines.len().saturating_sub(1);
                self.col = 0;
            }
            'i' => self.vim.mode = VimMode::Insert,
            'I' => {
                self.col = self.lines[self.row].chars().take_while(|c| c.is_whitespace()).count();
                self.vim.mode = VimMode::Insert;
            }
            'a' => {
                let len = self.lines[self.row].chars().count();
                if self.col < len {
                    self.col += 1;
                }
                self.vim.mode = VimMode::Insert;
            }
            'A' => {
                self.end();
                self.vim.mode = VimMode::Insert;
            }
            'o' => {
                self.end();
                self.newline();
                self.vim.mode = VimMode::Insert;
            }
            'O' => {
                self.home();
                self.checkpoint();
                self.lines.insert(self.row, String::new());
                self.col = 0;
                self.vim.mode = VimMode::Insert;
            }
            'x' => self.delete(),
            'X' => self.backspace(),
            'D' => self.kill_to_end(),
            'C' => {
                self.kill_to_end();
                self.vim.mode = VimMode::Insert;
            }
            'p' => {
                let len = self.lines[self.row].chars().count();
                if self.col < len {
                    self.col += 1;
                }
                self.yank();
            }
            'P' => self.yank(),
            'u' => self.undo(),
            'J' if self.row + 1 < self.lines.len() => {
                self.checkpoint();
                let next = self.lines.remove(self.row + 1);
                if !self.lines[self.row].is_empty() && !next.is_empty() {
                    self.lines[self.row].push(' ');
                }
                self.lines[self.row].push_str(next.trim_start());
            }
            'd' | 'c' | 'y' | 'g' => self.vim.pending = Some(ch),
            _ => {}
        }
        VimAction::Handled
    }

    fn delete_current_line(&mut self) {
        self.checkpoint();
        let killed = if self.lines.len() > 1 {
            let removed = self.lines.remove(self.row);
            if self.row >= self.lines.len() {
                self.row = self.lines.len() - 1;
            }
            removed
        } else {
            std::mem::take(&mut self.lines[0])
        };
        self.col = 0;
        self.push_kill(killed);
    }

    pub fn before_cursor(&self) -> &str {
        &self.lines[self.row][..self.byte_at(self.col)]
    }

    pub fn set(&mut self, text: &str) {
        self.drafts += 1;
        self.checkpoint();
        self.lines = text.split('\n').map(String::from).collect();
        self.row = self.lines.len() - 1;
        self.col = self.lines[self.row].chars().count();
    }

    /// Returns the text with `[Pasted text #n ...]` and `[Video #n]` tags expanded, without clearing the editor.
    pub fn expanded_text(&self) -> String {
        self.expand_tags(self.text())
    }

    fn expand_tags(&self, mut text: String) -> String {
        for (tag, paste) in &self.pastes {
            text = text.replace(tag, paste);
        }
        text
    }

    /// `text` with each paste this draft still holds as its tag again.
    fn fold_tags(&self, text: &str) -> String {
        self.pastes.iter().fold(text.to_string(), |text, (tag, paste)| text.replace(paste, tag))
    }

    /// What a `[Pasted text #n ...]` or `[Video #n]` tag stands for.
    pub fn pasted(&self, tag: &str) -> Option<&str> {
        self.pastes.iter().find(|(pasted, _)| pasted == tag).map(|(_, text)| text.as_str())
    }

    /// Snapshots `(raw_text, pastes)` and clears the editor for Ctrl+S draft stashing.
    pub fn take_draft(&mut self) -> (String, Vec<(String, String)>) {
        let text = self.text();
        let pastes = std::mem::take(&mut self.pastes);
        self.set("");
        self.undo.clear();
        (text, pastes)
    }

    /// Restores a previously stashed `(raw_text, pastes)` into the editor.
    pub fn restore_draft(&mut self, text: &str, pastes: Vec<(String, String)>) {
        self.pastes = pastes;
        self.set(text);
    }

    /// Replaces the editor text from an external editor (pastes were expanded before editing).
    pub fn set_from_external(&mut self, text: &str) {
        self.pastes.clear();
        self.set(text);
    }

    /// Returns the text with pastes expanded and clears the editor; non-empty text goes to history.
    pub fn take(&mut self) -> String {
        let text = self.expanded_text();
        self.pastes.clear();
        self.remember(&text);
        self.set("");
        self.undo.clear();
        text
    }

    /// Adds non-blank `text` to the Up arrow history unless it repeats the newest entry.
    pub fn remember(&mut self, text: &str) {
        if !text.trim().is_empty() && self.history.last().map(String::as_str) != Some(text) {
            self.history.push(text.to_string());
        }
        self.history_pos = None;
    }

    /// Inserts a paste longer than `PASTE_LINES` lines as a `[Pasted text #n +N lines]` tag that `take` expands.
    /// The same paste again at its tag puts the text itself in the tag's place.
    pub fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if text.lines().count() <= PASTE_LINES {
            self.insert(&text);
            return;
        }
        if let Some((tag, _)) = self.paste_at_cursor().filter(|(_, paste)| *paste == text) {
            self.expand(tag, &text);
            return;
        }
        let tag = format!("[Pasted text #{} +{} lines]", self.numbered("[Pasted text #"), text.lines().count());
        self.insert(&tag);
        self.pastes.push((tag, text));
    }

    /// The long paste whose tag the cursor is in or next to, with the tag's bytes in the cursor's line.
    pub fn paste_at_cursor(&self) -> Option<(Range<usize>, &str)> {
        let line = &self.lines[self.row];
        let cursor = self.byte_at(self.col);
        for (tag, paste) in self.pastes.iter().filter(|(tag, _)| tag.starts_with("[Pasted text #")) {
            for (start, _) in line.match_indices(tag) {
                let end = start + tag.len();
                if (start..=end).contains(&cursor) {
                    return Some((start..end, paste));
                }
            }
        }
        None
    }

    /// Replaces the paste tag `click` put the cursor in with its text; false when it is in none.
    pub fn expand_clicked(&mut self) -> bool {
        let cursor = self.byte_at(self.col);
        let Some((tag, paste)) = self.paste_at_cursor().filter(|(tag, _)| tag.contains(&cursor)) else { return false };
        let paste = paste.to_string();
        self.expand(tag, &paste);
        true
    }

    fn expand(&mut self, tag: Range<usize>, paste: &str) {
        self.checkpoint();
        let line = &mut self.lines[self.row];
        self.col = line[..tag.start].chars().count();
        line.replace_range(tag, "");
        self.insert_at_cursor(paste);
    }

    /// Inserts a dropped video as a `[Video #n]` tag that `take` expands to its path.
    pub fn paste_video(&mut self, path: &str) {
        let tag = format!("[Video #{}]", self.numbered("[Video #"));
        self.insert(&format!("{tag} "));
        self.pastes.push((tag, path.to_string()));
    }

    fn numbered(&self, prefix: &str) -> usize {
        self.pastes.iter().filter(|(tag, _)| tag.starts_with(prefix)).count() + 1
    }

    /// The `[Image #n]`, `[Video #n]` or paste tag right before or right after the cursor.
    /// Before also means before the space a pasted tag ends with, where the cursor lands.
    pub fn tag_at_cursor(&self) -> Option<&str> {
        if self.document {
            return None;
        }
        let line = &self.lines[self.row];
        let at = self.byte_at(self.col);
        let before = &line[..at];
        let before = before.strip_suffix(' ').unwrap_or(before);
        if let Some(open) = before.strip_suffix(']').and_then(|rest| rest.rfind('['))
            && is_tag(&before[open..])
        {
            return Some(&before[open..]);
        }
        let after = &line[at..];
        Some(&after[..=after.find(']')?]).filter(|tag| is_tag(tag))
    }

    pub fn insert(&mut self, text: &str) {
        let typed = text.chars().count() == 1 && !text.chars().all(char::is_whitespace);
        if !typed || self.typing_at != Some((self.row, self.col)) {
            self.checkpoint();
        }
        self.insert_at_cursor(text);
        self.typing_at = typed.then_some((self.row, self.col));
    }

    fn insert_at_cursor(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ");
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                self.break_line();
            }
            let at = self.byte_at(self.col);
            self.lines[self.row].insert_str(at, part);
            self.col += part.chars().count();
        }
    }

    pub fn newline(&mut self) {
        self.checkpoint();
        self.break_line();
    }

    /// Restores the text from before the last edit; a typed word counts as one edit.
    pub fn undo(&mut self) {
        while let Some((lines, row, col)) = self.undo.pop() {
            if lines != self.lines {
                (self.lines, self.row, self.col) = (lines, row, col);
                self.drafts += 1;
                break;
            }
        }
        self.typing_at = None;
    }

    // Edits that change nothing (backspace at the start) push a duplicate, which undo skips.
    fn checkpoint(&mut self) {
        self.undo.push((self.lines.clone(), self.row, self.col));
        // Each entry is a full copy, so a long paste followed by many edits would grow without end.
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.typing_at = None;
        self.last_yank = None;
        self.ghost = None;
    }

    /// The ring holds a paste written out: its tag stands for nothing once the message is sent.
    fn push_kill(&mut self, text: String) {
        if text.is_empty() {
            return;
        }
        let text = self.expand_tags(text);
        self.kill_ring.push(text);
        if self.kill_ring.len() > 32 {
            self.kill_ring.remove(0);
        }
    }

    pub fn yank(&mut self) {
        let Some(text) = self.kill_ring.last().map(|text| self.fold_tags(text)) else { return };
        let ring_index = self.kill_ring.len() - 1;
        let (start_row, start_col) = (self.row, self.col);
        self.insert(&text);
        let char_len = text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ").chars().count();
        self.last_yank = Some((start_row, start_col, char_len, ring_index));
    }

    pub fn yank_pop(&mut self) {
        let Some((start_row, start_col, char_len, ring_index)) = self.last_yank else { return };
        if self.kill_ring.len() < 2 {
            return;
        }
        let next_index = if ring_index == 0 { self.kill_ring.len() - 1 } else { ring_index - 1 };
        let replacement = self.fold_tags(&self.kill_ring[next_index]);
        self.checkpoint();
        // Replace the just-yanked text (same line or multi-line via flat range).
        let start_offset = self.flat_char_offset(start_row, start_col);
        let full = self.text();
        let start_byte = full.char_indices().nth(start_offset).map_or(full.len(), |(i, _)| i);
        let end_byte = full.char_indices().nth(start_offset + char_len).map_or(full.len(), |(i, _)| i);
        let norm = replacement.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ");
        let new_len = norm.chars().count();
        let mut updated = String::with_capacity(full.len() - (end_byte - start_byte) + norm.len());
        updated.push_str(&full[..start_byte]);
        updated.push_str(&norm);
        updated.push_str(&full[end_byte..]);
        self.lines = updated.split('\n').map(String::from).collect();
        let (end_row, end_col) = self.pos_from_flat_offset(start_offset + new_len);
        (self.row, self.col) = (end_row, end_col);
        self.last_yank = Some((start_row, start_col, new_len, next_index));
    }

    fn flat_char_offset(&self, row: usize, col: usize) -> usize {
        self.lines[..row].iter().map(|line| line.chars().count() + 1).sum::<usize>() + col
    }

    fn pos_from_flat_offset(&self, mut offset: usize) -> (usize, usize) {
        for (row, line) in self.lines.iter().enumerate() {
            let len = line.chars().count();
            if offset <= len {
                return (row, offset);
            }
            offset = offset.saturating_sub(len + 1);
        }
        let last = self.lines.len().saturating_sub(1);
        (last, self.lines[last].chars().count())
    }

    fn break_line(&mut self) {
        let at = self.byte_at(self.col);
        let rest = self.lines[self.row].split_off(at);
        self.row += 1;
        self.lines.insert(self.row, rest);
        self.col = 0;
    }

    pub fn backspace(&mut self) {
        self.checkpoint();
        if self.col > 0 {
            let end = self.byte_at(self.col);
            self.col -= self.step_back();
            let start = self.byte_at(self.col);
            self.lines[self.row].replace_range(start..end, "");
        } else if self.row > 0 {
            let line = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.lines[self.row].chars().count();
            self.lines[self.row].push_str(&line);
        }
    }

    pub fn delete(&mut self) {
        self.checkpoint();
        if self.col < self.lines[self.row].chars().count() {
            let (start, end) = (self.byte_at(self.col), self.byte_at(self.col + self.step_forward()));
            self.lines[self.row].replace_range(start..end, "");
        } else if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
        }
    }

    pub fn left(&mut self) {
        if self.col > 0 {
            self.col -= self.step_back();
        } else if self.row > 0 {
            self.row -= 1;
            self.col = self.lines[self.row].chars().count();
        }
    }

    pub fn right(&mut self) {
        if self.col < self.lines[self.row].chars().count() {
            self.col += self.step_forward();
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = 0;
        }
    }

    /// Chars from the cursor back over one `[Image #n]` or paste tag ending there, else over one step.
    fn step_back(&self) -> usize {
        self.tag_behind().unwrap_or_else(|| self.step_at(self.col - 1).0)
    }

    /// Chars from the cursor forward over one `[Image #n]` or paste tag starting there, else over one step.
    fn step_forward(&self) -> usize {
        self.tag_ahead().unwrap_or_else(|| self.step_at(self.col).1)
    }

    /// Chars from the cursor back to the start of the step that holds the char at `col`, and on to its end. The whole
    /// line is cut into steps: a joiner cut off from the letter it joins would count as a hidden character.
    fn step_at(&self, col: usize) -> (usize, usize) {
        let mut start = 0;
        for (step, _) in steps(&self.lines[self.row]) {
            let end = start + step.chars().count();
            if col < end {
                return (self.col - start, end.saturating_sub(self.col));
            }
            start = end;
        }
        (1, 1)
    }

    /// Chars of the `[Image #n]` or paste tag ending at the cursor.
    fn tag_behind(&self) -> Option<usize> {
        let before = &self.lines[self.row][..self.byte_at(self.col)];
        let tag = &before[before.strip_suffix(']')?.rfind('[')?..];
        (!self.document && is_tag(tag)).then(|| tag.chars().count())
    }

    /// Chars of the `[Image #n]` or paste tag starting at the cursor.
    fn tag_ahead(&self) -> Option<usize> {
        let after = &self.lines[self.row][self.byte_at(self.col)..];
        let end = after.find(']')?;
        (!self.document && is_tag(after)).then(|| after[..=end].chars().count())
    }

    /// Moves up a screen row, or to the previous history entry from the first row.
    pub fn up(&mut self, width: usize) {
        let (_, spots) = self.wrap(width);
        let here = self.cursor_spot(&spots);
        if here.row > 0 && self.move_to_row(&spots, here.row - 1, here.x) {
            return;
        }
        let pos = match self.history_pos {
            None if self.history.is_empty() || !self.is_empty() => return,
            None => self.history.len() - 1,
            Some(0) => return,
            Some(pos) => pos - 1,
        };
        self.history_pos = Some(pos);
        let entry = self.history[pos].clone();
        self.set(&entry);
    }

    pub fn down(&mut self, width: usize) {
        let (_, spots) = self.wrap(width);
        let here = self.cursor_spot(&spots);
        if self.move_to_row(&spots, here.row + 1, here.x) {
            return;
        }
        let Some(pos) = self.history_pos else { return };
        if pos + 1 < self.history.len() {
            self.history_pos = Some(pos + 1);
            let entry = self.history[pos + 1].clone();
            self.set(&entry);
        } else {
            self.history_pos = None;
            self.set("");
        }
    }

    /// Moves the cursor `rows` screen rows down (up when negative), stopping at the first or last row; never walks history.
    pub fn scroll(&mut self, width: usize, rows: isize) {
        let (wrapped, spots) = self.wrap(width);
        let here = self.cursor_spot(&spots);
        let row = here.row.saturating_add_signed(rows).min(wrapped.len() - 1);
        self.move_to_row(&spots, row, here.x);
    }

    /// Moves the cursor to the spot closest to screen column `x` on wrapped row `row`, as `render` lays it out.
    pub fn click(&mut self, width: usize, row: usize, x: usize) {
        let (_, spots) = self.wrap(width);
        self.move_to_row(&spots, row, x);
    }

    pub fn home(&mut self) {
        self.col = 0;
    }

    pub fn end(&mut self) {
        self.col = self.lines[self.row].chars().count();
    }

    // A tag is one character of the word it touches: its spaces end no word.
    fn word_left(&mut self) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        while self.col > 0 && chars[self.col - 1].is_whitespace() {
            self.col -= 1;
        }
        while self.col > 0 && !chars[self.col - 1].is_whitespace() {
            self.col -= if chars[self.col - 1] == ']' { self.tag_behind().unwrap_or(1) } else { 1 };
        }
    }

    fn word_right(&mut self) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        while self.col < chars.len() && chars[self.col].is_whitespace() {
            self.col += 1;
        }
        while self.col < chars.len() && !chars[self.col].is_whitespace() {
            self.col += if chars[self.col] == '[' { self.tag_ahead().unwrap_or(1) } else { 1 };
        }
    }

    fn delete_word_back(&mut self) {
        self.checkpoint();
        let end = self.col;
        self.word_left();
        let (from, to) = (self.byte_at(self.col), self.byte_at(end));
        let killed = self.lines[self.row][from..to].to_string();
        self.lines[self.row].replace_range(from..to, "");
        self.push_kill(killed);
    }

    fn delete_word_forward(&mut self) {
        self.checkpoint();
        let start = self.col;
        self.word_right();
        let end = self.col;
        self.col = start;
        let (from, to) = (self.byte_at(start), self.byte_at(end));
        let killed = self.lines[self.row][from..to].to_string();
        self.lines[self.row].replace_range(from..to, "");
        self.push_kill(killed);
    }

    /// Deletes to the line start; at the start it joins the line to the previous one, like Cmd+Backspace on macOS.
    fn kill_to_start(&mut self) {
        self.checkpoint();
        if self.col == 0 {
            self.backspace();
            return;
        }
        let at = self.byte_at(self.col);
        let killed = self.lines[self.row][..at].to_string();
        self.lines[self.row].replace_range(..at, "");
        self.col = 0;
        self.push_kill(killed);
    }

    /// The line-editing keys every text input shares; false when the key is not one of them.
    pub fn edit_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let cmd = key.modifiers.contains(KeyModifiers::SUPER);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Char(ch) if ctrl && alt && ch.is_ascii_alphabetic() => return false,
            KeyCode::Backspace if cmd => self.kill_to_start(),
            KeyCode::Backspace if alt || ctrl => self.delete_word_back(),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete if alt || ctrl => self.delete_word_forward(),
            KeyCode::Delete => self.delete(),
            KeyCode::Left if alt || ctrl => self.word_left(),
            KeyCode::Right if alt || ctrl => self.word_right(),
            KeyCode::Left if cmd => self.home(),
            KeyCode::Right if cmd => self.end(),
            KeyCode::Left => self.left(),
            KeyCode::Right => self.right(),
            KeyCode::Home => self.home(),
            KeyCode::End => self.end(),
            // Unix: Ctrl+Z suspends the client; undo is Ctrl+_ / Ctrl+Shift+- (and Cmd+Z on macOS). Windows keeps Ctrl+Z as undo.
            // A terminal without the Kitty protocol sends Ctrl+_ as 0x1F, which crossterm reads as Ctrl+7.
            KeyCode::Char('_' | '7') if ctrl => self.undo(),
            KeyCode::Char('-') if ctrl && shift => self.undo(),
            KeyCode::Char('z') if cmd || (cfg!(windows) && ctrl) => self.undo(),
            KeyCode::Char('a') if ctrl => self.home(),
            KeyCode::Char('e') if ctrl => self.end(),
            KeyCode::Char('w') if ctrl => self.delete_word_back(),
            // VTE and xterm send Ctrl+Backspace as ^H.
            KeyCode::Char('h') if ctrl => self.delete_word_back(),
            KeyCode::Char('u') if ctrl => self.kill_to_start(),
            KeyCode::Char('k') if ctrl => self.kill_to_end(),
            KeyCode::Char('y') if ctrl => self.yank(),
            KeyCode::Char('y') if alt && !ctrl => self.yank_pop(),
            KeyCode::Char('¥') if cfg!(target_os = "macos") => self.yank_pop(),
            KeyCode::Char('d') if alt && !ctrl => self.delete_word_forward(),
            KeyCode::Char('∂') if cfg!(target_os = "macos") => self.delete_word_forward(),
            KeyCode::Char('b') if alt => self.word_left(),
            KeyCode::Char('f') if alt => self.word_right(),
            KeyCode::Char(ch) if types_text(&key) => self.insert(&ch.to_string()),
            _ => return false,
        }
        true
    }

    /// One-line view with a `CURSOR` marker for the terminal cursor, `mask` hides each char (API keys).
    pub fn field(&self, mask: Option<char>) -> String {
        let show = |text: &str| match mask {
            Some(mask) => mask.to_string().repeat(text.chars().count()),
            None => text.to_string(),
        };
        let line = &self.lines[self.row];
        let at = self.byte_at(self.col);
        format!("{}{CURSOR}{}", show(&line[..at]), show(&line[at..]))
    }

    fn kill_to_end(&mut self) {
        self.checkpoint();
        let at = self.byte_at(self.col);
        let killed = self.lines[self.row][at..].to_string();
        self.lines[self.row].truncate(at);
        self.push_kill(killed);
    }

    fn byte_at(&self, col: usize) -> usize {
        self.lines[self.row].char_indices().nth(col).map_or(self.lines[self.row].len(), |(i, _)| i)
    }

    /// Rows for `width` columns behind a "❯ " prompt, plus the cursor as (x, row index).
    pub(super) fn prefix(&self) -> &'static str {
        if self.document {
            ""
        } else if self.lines[0].starts_with('!') {
            crate::process::Shell::active().prompt()
        } else {
            "❯ "
        }
    }

    pub fn render(&self, width: usize) -> (Vec<Line>, (usize, usize)) {
        let (rows, spots) = self.wrap(width);
        let cursor = self.cursor_spot(&spots);
        let first = self.prefix();
        let indent = " ".repeat(display_width(first));
        let style = if self.lines[0].starts_with('!') { SHELL_PROMPT } else { PROMPT };
        let mut lines = Vec::new();
        let mut carry = String::new();
        let mut last_line = usize::MAX;
        for (index, (line_index, row)) in rows.into_iter().enumerate() {
            if line_index != last_line {
                carry.clear();
            }
            last_line = line_index;
            let (spans, next_carry) = mark_links(&carry, &row);
            carry = next_carry;
            let mut line = vec![span(if index == 0 { first } else { &indent }, style)];
            line.extend(spans);
            lines.push(line);
        }
        if self.is_empty()
            && let Some(ghost) = &self.ghost
            && let Some(first_line) = lines.first_mut()
        {
            let room = width.saturating_sub(display_width(first)).max(1);
            // Each code in a span of its own: next to other text than in the whole suggestion a joiner could pass for a joining one.
            let mut shown: Vec<(String, bool)> = Vec::new();
            let mut used = 0;
            for (step, hidden) in steps(ghost) {
                let w = step_width(step, hidden);
                if used + w > room {
                    // As in `wrap`: without its next letter a joiner would show as a code.
                    if let Some((text, false)) = shown.last_mut() {
                        text.truncate(text.trim_end_matches(JOINERS).len());
                    }
                    break;
                }
                used += w;
                match shown.last_mut() {
                    Some((text, false)) if !hidden => text.push_str(step),
                    _ => shown.push((step.into(), hidden)),
                }
            }
            first_line.extend(shown.into_iter().filter(|(text, _)| !text.is_empty()).map(|(text, _)| span(text, super::render::DIM)));
        }
        if let Some(tag_length) = self.tag_ahead() {
            let tag_end = self.col + tag_length;
            let end = spots.iter().find(|spot| spot.line == self.row && spot.col == tag_end).expect("a tag ends inside the text");
            for (row, line) in lines.iter_mut().enumerate().take(end.row + 1).skip(cursor.row) {
                let from = if row == cursor.row { cursor.x } else { display_width(first) };
                let to = if row == end.row { end.x } else { usize::MAX };
                *line = select(line, from, to);
            }
        }
        (lines, (cursor.x, cursor.row))
    }

    /// The visible rows of a document, including the terminal cursor marker.
    pub fn document_rows(&self, width: usize, height: usize) -> Vec<Line> {
        let (mut rows, spots) = self.wrap(width);
        let cursor = self.cursor_spot(&spots);
        let first = spots.iter().find(|spot| spot.row == cursor.row).unwrap();
        let line = &mut rows[cursor.row].1;
        let byte = line.char_indices().nth(cursor.col - first.col).map_or(line.len(), |(byte, _)| byte);
        line.insert(byte, CURSOR);
        rows.into_iter().skip((cursor.row + 1).saturating_sub(height)).take(height).map(|(_, text)| vec![span(text, PLAIN)]).collect()
    }

    /// Wraps the text to `width` and returns the rows plus the screen spot of every cursor position.
    fn wrap(&self, width: usize) -> (Vec<(usize, String)>, Vec<Spot>) {
        let shell = !self.document && self.lines[0].starts_with('!');
        let prefix = display_width(self.prefix());
        let room = width.saturating_sub(prefix).max(1);
        let mut rows = Vec::new();
        let mut spots: Vec<Spot> = Vec::new();
        for (line_index, line) in self.lines.iter().enumerate() {
            let mut current = String::new();
            let mut used = 0;
            // Byte length, spot count and width of `current` right after its last space.
            let mut after_space: Option<(usize, usize, usize)> = None;
            let mut col = 0;
            // An emoji of several code points, like 👨‍👩‍👧, is one step two columns wide.
            let mut ahead = steps(line).into_iter().peekable();
            while let Some((step, hidden)) = ahead.next() {
                let w = step_width(step, hidden);
                // A joiner goes to the next row with the letter it joins: alone at the end of this one it would show as a code.
                let joined = if !hidden && used > 0 && step.ends_with(JOINERS) { ahead.peek().map_or(0, |&(next, hidden)| step_width(next, hidden)) } else { 0 };
                if used + w + joined > room {
                    match after_space.take() {
                        Some((bytes, spot_count, width)) if step != " " => {
                            let word = current.split_off(bytes);
                            rows.push((line_index, std::mem::replace(&mut current, word)));
                            used -= width;
                            for spot in &mut spots[spot_count..] {
                                spot.row += 1;
                                spot.x -= width;
                            }
                        }
                        _ => {
                            rows.push((line_index, std::mem::take(&mut current)));
                            used = 0;
                        }
                    }
                }
                let first = col;
                for _ in step.chars() {
                    spots.push(Spot { line: line_index, col, x: prefix + used, row: rows.len() });
                    col += 1;
                }
                // The "$ " prompt stands in for the leading `!`.
                if shell && line_index == 0 && first == 0 {
                    continue;
                }
                current.push_str(step);
                used += w;
                if step == " " {
                    after_space = Some((current.len(), spots.len(), used));
                }
            }
            if line_index == self.row && self.col >= line.chars().count() && used >= room {
                rows.push((line_index, std::mem::take(&mut current)));
                used = 0;
            }
            spots.push(Spot { line: line_index, col: line.chars().count(), x: prefix + used, row: rows.len() });
            rows.push((line_index, current));
        }
        (rows, spots)
    }

    fn cursor_spot(&self, spots: &[Spot]) -> Spot {
        *spots.iter().find(|spot| spot.line == self.row && spot.col == self.col).expect("the cursor is always inside the text")
    }

    /// Moves to the closest column on the screen row `row`; returns false when that row does not exist.
    fn move_to_row(&mut self, spots: &[Spot], row: usize, x: usize) -> bool {
        let Some(target) = spots.iter().filter(|spot| spot.row == row).min_by_key(|spot| spot.x.abs_diff(x)) else { return false };
        self.row = target.line;
        self.col = target.col;
        true
    }
}

/// Columns of a step: the code of a hidden character, else the glyph. A joiner the text needs is no code, though alone it would be.
fn step_width(step: &str, hidden: bool) -> usize {
    if hidden { display_width(step) } else { drawn_width(step) }
}

/// `row` as spans with its URLs underlined, plus the URL `row` ends inside so the next row keeps underlining it.
/// `carry` is that URL from the row above; a row that ends mid-word carries the whole word on, as the URL may continue.
fn mark_links(carry: &str, row: &str) -> (Line, String) {
    let joined = format!("{carry}{row}");
    let mut out = Line::new();
    let mut next_carry = String::new();
    let mut emitted = carry.len();
    let mut rest = joined.as_str();
    while let Some((_, url, after)) = split_link(rest) {
        let end = joined.len() - after.len();
        let url_start = end - url.len();
        rest = after;
        if end <= emitted {
            continue;
        }
        let visible_start = url_start.max(emitted);
        push(&mut out, &joined[emitted..visible_start], PLAIN);
        push(&mut out, &joined[visible_start..end], PLAIN.underline());
        emitted = end;
        if !after.contains(char::is_whitespace) {
            next_carry = joined[url_start..].to_string();
        }
    }
    push(&mut out, &joined[emitted..], PLAIN);
    (out, next_carry)
}

fn push(line: &mut Line, text: &str, style: Style) {
    if !text.is_empty() {
        line.push(span(text, style));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_and_deletes_treat_an_image_tag_as_one_character() {
        let mut editor = Editor::from_text("a [Image #1]");
        editor.left();
        assert_eq!(editor.col, 2);
        editor.right();
        assert_eq!(editor.col, 12);
        editor.backspace();
        assert_eq!(editor.text(), "a ");
        let mut editor = Editor::from_text("[Pasted text #1 +4 lines] b");
        editor.home();
        editor.delete();
        assert_eq!(editor.text(), " b");
        let mut editor = Editor::from_text("x]");
        editor.backspace();
        assert_eq!(editor.text(), "x");
    }

    #[test]
    fn the_cursor_on_an_image_tag_selects_the_whole_tag() {
        let mut editor = Editor::from_text("a [Image #1] b");
        editor.end();
        let selected = |editor: &Editor| -> String {
            let (lines, _) = editor.render(40);
            lines[0].iter().filter(|span| span.style.selected).map(|span| span.text.as_str()).collect()
        };
        assert_eq!(selected(&editor), "");
        editor.left();
        editor.left();
        editor.left();
        assert_eq!(selected(&editor), "[Image #1]");
    }

    #[test]
    fn editing_across_lines() {
        let mut editor = Editor::new();
        editor.insert("ab\ncd");
        editor.home();
        editor.backspace();
        assert_eq!(editor.text(), "abcd");
        editor.insert("ż");
        editor.word_left();
        editor.kill_to_end();
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn undo_steps_back_a_typed_word_or_an_edit_at_a_time() {
        let mut editor = Editor::new();
        for ch in "ab cd".chars() {
            editor.insert(&ch.to_string());
        }
        editor.backspace();
        editor.undo();
        assert_eq!(editor.text(), "ab cd");
        editor.undo();
        assert_eq!(editor.text(), "ab ");
        editor.undo();
        assert_eq!(editor.text(), "ab");
        editor.undo();
        editor.undo();
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn kill_to_start_clears_the_line_then_removes_it() {
        let mut editor = Editor::new();
        editor.insert("ab\ncd");
        editor.kill_to_start();
        assert_eq!(editor.text(), "ab\n");
        editor.kill_to_start();
        assert_eq!(editor.text(), "ab");
        assert_eq!(editor.render(10).0.len(), 1);
    }

    #[test]
    fn panel_fields_share_the_macos_editing_keys() {
        let key = |code, modifiers| KeyEvent::new(code, modifiers);
        let mut field = Editor::from_text("one two three");
        field.edit_key(key(KeyCode::Backspace, KeyModifiers::ALT));
        assert_eq!(field.text(), "one two ");
        field.edit_key(key(KeyCode::Left, KeyModifiers::ALT));
        assert_eq!(field.field(None), format!("one {CURSOR}two "));
        field.edit_key(key(KeyCode::Backspace, KeyModifiers::SUPER));
        assert_eq!(field.field(Some('•')), format!("{CURSOR}••••"));
    }

    #[test]
    fn ctrl_h_deletes_a_word_like_ctrl_backspace_in_linux_terminals() {
        let mut field = Editor::from_text("one two three");
        field.edit_key(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::CONTROL));
        assert_eq!(field.text(), "one two ");
    }

    #[test]
    fn alt_gr_types_polish_letters_on_windows() {
        let mut field = Editor::new();
        let ctrl_alt = |ch| KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL | KeyModifiers::ALT);
        field.edit_key(ctrl_alt('ą'));
        field.edit_key(ctrl_alt('@'));
        assert_eq!(field.text(), "ą@");
        assert!(!field.edit_key(ctrl_alt('x')), "ctrl-alt-x on Linux and macOS is a shortcut, not a typed x");
        assert_eq!(field.text(), "ą@");
    }

    #[test]
    fn the_cursor_steps_over_a_whole_grapheme() {
        // `ą` from a macOS file name: `a` and a combining ogonek. Then a family emoji, five code points two columns wide.
        let mut editor = Editor::from_text("a\u{328}👨‍👩‍👧x");
        assert_eq!(editor.render(40).1, (2 + 1 + 2 + 1, 0));
        editor.left();
        editor.left();
        assert_eq!(editor.render(40).1, (3, 0));
        editor.backspace();
        assert_eq!(editor.text(), "👨‍👩‍👧x");
        editor.delete();
        assert_eq!(editor.text(), "x");
    }

    #[test]
    fn a_hidden_character_takes_its_code_on_screen_and_one_step_in_the_text() {
        let mut editor = Editor::new();
        editor.paste("ab\u{200B}cd\u{E0041}");
        let shown = |editor: &Editor, width| {
            let (lines, cursor) = editor.render(width);
            assert!(lines.iter().all(|line| super::super::render::line_width(line) <= width), "{lines:?}");
            (lines.iter().map(|line| super::super::render::text_in(line, 0, usize::MAX)).collect::<Vec<_>>(), cursor)
        };
        assert_eq!(shown(&editor, 40), (vec!["❯ abU+200BcdU+E0041".to_string()], (19, 0)));
        // A row breaks around a code, not in it.
        assert_eq!(shown(&editor, 10), (vec!["❯ abU+200B".to_string(), "  cd".to_string(), "  U+E0041".to_string()], (9, 2)));
        editor.left();
        assert_eq!(editor.render(40).1, (12, 0));
        editor.click(40, 0, 9);
        assert_eq!((editor.col, editor.render(40).1), (3, (10, 0)), "a click on a code lands on its nearer side");
        editor.backspace();
        assert_eq!(editor.text(), "abcd\u{E0041}");
        editor.undo();
        assert_eq!(editor.take(), "ab\u{200B}cd\u{E0041}", "what is sent is what was pasted");

        // The one-row field and the document view place the cursor the same way.
        let mut editor = Editor::from_text("x\u{202E}y");
        editor.left();
        let mut field = vec![vec![span(editor.field(None), PLAIN)]];
        assert_eq!(super::super::render::take_cursor(&mut field), Some((7, 0)));
        assert_eq!(super::super::render::take_cursor(&mut editor.document_rows(20, 3)), Some((7, 0)));
    }

    #[test]
    fn the_cursor_counts_no_columns_for_a_joiner_that_stays_hidden() {
        for (word, columns) in [("CPU\u{200C}ها", 5), ("ᠨ\u{180E}ᠠ", 2)] {
            let mut editor = Editor::from_text(word);
            assert_eq!(editor.render(40).1, (2 + columns, 0), "{word}");
            editor.left();
            assert_eq!(super::super::render::take_cursor(&mut [vec![span(editor.field(None), PLAIN)]]).map(|(x, _)| x), Some(editor.render(40).1.0 - 2));
        }
    }

    #[test]
    fn a_joiner_keeps_its_place_in_the_word_for_the_arrows_and_a_row_break() {
        let mut editor = Editor::from_text("CPU\u{200C}ها");
        let mut stops = Vec::new();
        while editor.col > 0 {
            editor.left();
            stops.push(editor.col);
        }
        assert_eq!(stops, [5, 4, 2, 1, 0]);
        while editor.col < 6 {
            editor.right();
            stops.push(editor.col);
        }
        assert_eq!(stops[5..], [1, 2, 4, 5, 6]);
        let rows = |lines: &[Line]| lines.iter().map(|line| super::super::render::text_in(line, 0, usize::MAX)).collect::<Vec<_>>();
        assert_eq!(rows(&editor.render(5).0), ["❯ CP", "  U\u{200C}ها", "  "], "the last row is the cursor's");
        let mut empty = Editor::new();
        empty.ghost = Some("CPU\u{200C}ها".into());
        assert_eq!(rows(&empty.render(5).0), ["❯ CPU"]);
        empty.ghost = Some("a\u{200C}b".into());
        assert_eq!(rows(&empty.render(9).0), ["❯ aU+200C"], "one that joins nothing keeps its code");
        empty.ghost = Some("ب\u{200C}\u{200C}b".into());
        assert_eq!(rows(&empty.render(9).0), ["❯ بU+200C"], "also when the cut leaves it behind a letter");
    }

    #[test]
    fn history_walks_back_and_forth_from_an_empty_editor() {
        let mut editor = Editor::new();
        editor.insert("one");
        editor.take();
        editor.insert("two");
        editor.take();
        editor.up(80);
        assert_eq!(editor.text(), "two");
        editor.up(80);
        assert_eq!(editor.text(), "one");
        editor.down(80);
        editor.down(80);
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn wraps_at_word_boundaries() {
        let mut editor = Editor::new();
        editor.insert("aa bbb cccc");
        let (lines, cursor) = editor.render(10);
        let rows: Vec<String> = lines.iter().map(|line| line.iter().map(|s| s.text.as_str()).collect()).collect();
        assert_eq!((rows, cursor), (vec!["❯ aa bbb ".to_string(), "  cccc".to_string()], (6, 1)));
    }

    #[test]
    fn a_leading_bang_shows_as_a_dollar_prompt() {
        let mut editor = Editor::new();
        let rows = |editor: &Editor| editor.render(20).0.iter().map(|line| line.iter().map(|s| s.text.as_str()).collect::<String>()).collect::<Vec<_>>();
        editor.insert("hi\nthere");
        assert_eq!(rows(&editor), ["❯ hi", "  there"]);
        editor.set("!ls");
        assert_eq!(rows(&editor), ["$ ls"]);
        assert_eq!(editor.render(20).1, (4, 0));
        assert_eq!(editor.render(20).0[0][0].style, SHELL_PROMPT);
    }

    #[test]
    fn cursor_wraps_with_the_text() {
        let mut editor = Editor::new();
        editor.insert("abcdef");
        let (rows, cursor) = editor.render(6);
        assert_eq!(rows.len(), 2);
        assert_eq!(cursor, (4, 1));
    }

    #[test]
    fn a_wrapped_url_is_underlined_on_every_row() {
        let mut editor = Editor::new();
        editor.insert("see https://xy/abcdefgh ok\nhttps://z\nnot");
        let rows = editor.render(12).0;
        let underlined = |row: &Line| row.iter().filter(|s| s.style.underline).map(|s| s.text.as_str()).collect::<String>();
        assert_eq!(rows.iter().map(underlined).collect::<Vec<_>>(), ["", "https://xy", "/abcdefgh", "", "https://z", ""]);
    }

    #[test]
    fn up_and_down_move_through_wrapped_rows() {
        let mut editor = Editor::new();
        editor.insert("abcdef");
        editor.up(6);
        assert_eq!(editor.render(6).1, (4, 0));
        editor.down(6);
        assert_eq!(editor.render(6).1, (4, 1));
        assert_eq!(editor.text(), "abcdef");
    }

    #[test]
    fn the_same_paste_again_at_its_tag_expands_it_in_one_undo_step() {
        let mut editor = Editor::from_text("ż ");
        editor.paste("1\n2\n3\n4");
        editor.paste("1\r\n2\r\n3\r\n4");
        assert_eq!(editor.text(), "ż 1\n2\n3\n4");
        editor.undo();
        assert_eq!(editor.text(), "ż [Pasted text #1 +4 lines]");
        editor.paste("5\n6\n7\n8");
        assert_eq!(editor.text(), "ż [Pasted text #1 +4 lines][Pasted text #2 +4 lines]");
        editor.insert(" ");
        editor.paste("5\n6\n7\n8");
        assert_eq!(editor.take(), "ż 1\n2\n3\n45\n6\n7\n8 5\n6\n7\n8");
    }

    #[test]
    fn a_long_paste_shows_as_a_tag_that_take_expands() {
        let mut editor = Editor::new();
        editor.paste("a\nb\nc");
        editor.paste("1\r\n2\r\n3\r\n4");
        assert_eq!(editor.text(), "a\nb\nc[Pasted text #1 +4 lines]");
        assert_eq!(editor.take(), "a\nb\nc1\n2\n3\n4");
    }

    #[test]
    fn a_word_key_takes_a_paste_tag_whole_and_the_kill_ring_outlives_the_tag() {
        let press = |editor: &mut Editor, code: KeyCode, modifiers: KeyModifiers| assert!(editor.edit_key(KeyEvent::new(code, modifiers)));
        let mut editor = Editor::from_text("see ");
        editor.paste("1\n2\n3\n4");
        editor.insert(" now");
        press(&mut editor, KeyCode::Left, KeyModifiers::ALT);
        press(&mut editor, KeyCode::Left, KeyModifiers::ALT);
        assert_eq!(editor.before_cursor(), "see ");
        press(&mut editor, KeyCode::Delete, KeyModifiers::CONTROL);
        assert_eq!(editor.text(), "see  now");
        press(&mut editor, KeyCode::Char('y'), KeyModifiers::CONTROL);
        assert_eq!(editor.text(), "see [Pasted text #1 +4 lines] now");
        press(&mut editor, KeyCode::Char('w'), KeyModifiers::CONTROL);
        assert_eq!(editor.text(), "see  now");
        // The next message counts its tags from 1 again: the ring must not give back another paste.
        editor.take();
        editor.paste("5\n6\n7\n8");
        press(&mut editor, KeyCode::Char('y'), KeyModifiers::CONTROL);
        assert_eq!(editor.take(), "5\n6\n7\n81\n2\n3\n4");
    }

    #[test]
    fn a_dropped_video_shows_as_a_tag_that_take_expands_to_its_path() {
        let mut editor = Editor::new();
        editor.paste("1\n2\n3\n4");
        editor.paste_video("/a b.mp4");
        assert_eq!(editor.text(), "[Pasted text #1 +4 lines][Video #1] ");
        assert_eq!(editor.tag_at_cursor(), Some("[Video #1]"));
        assert_eq!(editor.pasted("[Video #1]"), Some("/a b.mp4"));
        editor.left();
        editor.left();
        assert_eq!(editor.tag_at_cursor(), Some("[Pasted text #1 +4 lines]"));
        editor.end();
        editor.insert("x");
        assert_eq!(editor.tag_at_cursor(), None);
        assert_eq!(editor.take(), "1\n2\n3\n4/a b.mp4 x");
    }

    #[test]
    fn scroll_moves_the_cursor_by_rows_without_walking_history() {
        let mut editor = Editor::new();
        editor.insert("old");
        editor.take();
        editor.insert("1\n2\n3");
        editor.scroll(80, -5);
        assert_eq!(editor.render(80).1, (3, 0));
        editor.scroll(80, -1);
        editor.scroll(80, 1);
        assert_eq!((editor.text(), editor.render(80).1), ("1\n2\n3".into(), (3, 1)));
    }

    #[test]
    fn click_puts_the_cursor_at_the_nearest_spot_on_the_row() {
        let mut editor = Editor::new();
        editor.insert("abc\nde");
        editor.click(80, 0, 3);
        assert_eq!(editor.render(80).1, (3, 0));
        editor.insert("X");
        assert_eq!(editor.text(), "aXbc\nde");
        editor.click(80, 1, 40);
        assert_eq!(editor.render(80).1, (4, 1));
        editor.click(80, 0, 0);
        assert_eq!(editor.render(80).1, (2, 0));
    }

    #[test]
    fn readline_kill_ring_yank_alt_d_and_ctrl_underscore_undo() {
        let mut editor = Editor::new();
        editor.insert("alpha beta gamma");
        // Move to start and delete "alpha" with Alt+D
        editor.home();
        assert!(editor.edit_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::ALT)));
        assert_eq!(editor.text(), " beta gamma");
        // Kill rest of line with Ctrl+K
        assert!(editor.edit_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL)));
        assert_eq!(editor.text(), "");
        // Ctrl+Y yanks newest kill (" beta gamma"), Alt+Y cycles to "alpha"
        assert!(editor.edit_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL)));
        assert_eq!(editor.text(), " beta gamma");
        assert!(editor.edit_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::ALT)));
        assert_eq!(editor.text(), "alpha");
        // Ctrl+_ undoes the yank-pop back to " beta gamma", also as a terminal without the Kitty protocol sends it
        for undo in ['_', '7'] {
            assert!(editor.edit_key(KeyEvent::new(KeyCode::Char(undo), KeyModifiers::CONTROL)));
            assert_eq!(editor.text(), " beta gamma");
            editor.edit_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
        }
    }
}
