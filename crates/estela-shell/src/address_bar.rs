//! The address bar: the text at the top of the window, and what typing does.
//!
//! No window here — just state — so it is easy to test. The shell draws it
//! and hands it keys.

/// The url the user is typing, and whether they are typing it now.
#[derive(Debug, Default)]
pub struct AddressBar {
    text: String,
    /// Byte index of the cursor inside `text`, always on a char boundary.
    cursor: usize,
    editing: bool,
    /// The text before this edit started, so Escape can put it back.
    before_edit: String,
}

impl AddressBar {
    pub fn new() -> Self {
        AddressBar::default()
    }

    /// Show a url without editing it — what the bar says when it is idle.
    pub fn show(&mut self, url: &str) {
        self.text = url.to_string();
        self.cursor = self.text.len();
        self.editing = false;
    }

    /// Start editing: remember the old text, put the cursor at the end.
    pub fn focus(&mut self) {
        self.before_edit = self.text.clone();
        self.cursor = self.text.len();
        self.editing = true;
    }

    /// Stop editing, keeping the text as it is.
    pub fn unfocus(&mut self) {
        self.editing = false;
    }

    pub fn is_editing(&self) -> bool {
        self.editing
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// How many characters sit before the cursor — the shell needs it to
    /// draw the cursor block.
    pub fn cursor_chars(&self) -> usize {
        self.text[..self.cursor].chars().count()
    }

    /// Type a character at the cursor. Does nothing when not editing.
    pub fn type_char(&mut self, c: char) {
        if !self.editing {
            return;
        }
        self.text.insert(self.cursor, c);
        self.cursor += c.len_utf8();
    }

    /// Delete the character before the cursor. Does nothing when not editing.
    pub fn backspace(&mut self) {
        if !self.editing || self.cursor == 0 {
            return;
        }
        let prev = self.text[..self.cursor]
            .char_indices()
            .last()
            .map(|(i, _)| i)
            .unwrap_or(0);
        self.text.remove(prev);
        self.cursor = prev;
    }

    /// Delete the character after the cursor. Does nothing when not editing.
    pub fn delete(&mut self) {
        if !self.editing || self.cursor >= self.text.len() {
            return;
        }
        self.text.remove(self.cursor);
    }

    pub fn move_left(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.cursor = self.text[..self.cursor]
            .char_indices()
            .last()
            .map(|(i, _)| i)
            .unwrap_or(0);
    }

    pub fn move_right(&mut self) {
        if self.cursor < self.text.len() {
            self.cursor += self.text[self.cursor..].chars().next().unwrap().len_utf8();
        }
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.len();
    }

    /// The url to load, or nothing when the bar is empty. A bare host gets
    /// `https://` in front, like every other browser. Stops editing.
    pub fn submit(&mut self) -> Option<String> {
        let typed = self.text.trim().to_string();
        self.editing = false;
        if typed.is_empty() {
            return None;
        }
        if typed.contains("://") {
            Some(typed)
        } else {
            Some(format!("https://{typed}"))
        }
    }

    /// Give up on this edit: the old text comes back.
    pub fn cancel(&mut self) {
        self.text = std::mem::take(&mut self.before_edit);
        self.cursor = self.text.len();
        self.editing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_sets_the_text_without_editing() {
        let mut bar = AddressBar::new();
        bar.show("http://example.com/");
        assert_eq!(bar.text(), "http://example.com/");
        assert!(!bar.is_editing());
    }

    #[test]
    fn typing_only_works_while_editing() {
        let mut bar = AddressBar::new();
        bar.show("http://a.test/");
        bar.type_char('x');
        assert_eq!(bar.text(), "http://a.test/");

        bar.focus();
        bar.type_char('x');
        assert_eq!(bar.text(), "http://a.test/x");
    }

    #[test]
    fn backspace_deletes_before_the_cursor() {
        let mut bar = AddressBar::new();
        bar.show("http://ab.test/");
        bar.focus();
        for _ in 0..6 {
            bar.move_left();
        }
        bar.backspace();
        assert_eq!(bar.text(), "http://a.test/");
    }

    #[test]
    fn backspace_at_the_start_does_nothing() {
        let mut bar = AddressBar::new();
        bar.show("ab");
        bar.focus();
        bar.home();
        bar.backspace();
        assert_eq!(bar.text(), "ab");
    }

    #[test]
    fn delete_removes_the_character_after_the_cursor() {
        let mut bar = AddressBar::new();
        bar.show("abc");
        bar.focus();
        bar.home();
        bar.delete();
        assert_eq!(bar.text(), "bc");
        bar.delete();
        assert_eq!(bar.text(), "c");
    }

    #[test]
    fn cursor_walks_both_ways_and_stops_at_the_ends() {
        let mut bar = AddressBar::new();
        bar.show("abc");
        bar.focus();
        assert_eq!(bar.cursor_chars(), 3);
        bar.move_left();
        bar.move_left();
        assert_eq!(bar.cursor_chars(), 1);
        bar.move_left();
        bar.move_left();
        assert_eq!(bar.cursor_chars(), 0);
        bar.move_right();
        bar.move_right();
        bar.move_right();
        bar.move_right();
        assert_eq!(bar.cursor_chars(), 3);
    }

    #[test]
    fn submit_adds_https_to_a_bare_host() {
        let mut bar = AddressBar::new();
        bar.show("example.com");
        bar.focus();
        assert_eq!(bar.submit().as_deref(), Some("https://example.com"));
        assert!(!bar.is_editing());
    }

    #[test]
    fn submit_keeps_a_scheme_the_user_typed() {
        let mut bar = AddressBar::new();
        bar.show("http://example.com/");
        bar.focus();
        assert_eq!(bar.submit().as_deref(), Some("http://example.com/"));
    }

    #[test]
    fn submit_on_an_empty_bar_loads_nothing() {
        let mut bar = AddressBar::new();
        bar.show("");
        bar.focus();
        assert_eq!(bar.submit(), None);
    }

    #[test]
    fn cancel_puts_the_old_text_back() {
        let mut bar = AddressBar::new();
        bar.show("http://example.com/");
        bar.focus();
        bar.type_char('x');
        bar.type_char('y');
        bar.cancel();
        assert_eq!(bar.text(), "http://example.com/");
        assert!(!bar.is_editing());
    }
}
