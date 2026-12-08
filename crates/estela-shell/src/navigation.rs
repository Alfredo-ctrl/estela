//! Navigation history: where this window has been, and where it can go back to.
//!
//! Just a stack of urls — no window, no network — so it is easy to test.

/// The urls one window has visited.
#[derive(Debug, Default)]
pub struct History {
    back: Vec<String>,
    current: Option<String>,
    forward: Vec<String>,
}

impl History {
    pub fn new() -> Self {
        History::default()
    }

    /// The page on screen now, if any.
    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Go to a new url: the current page becomes a back step, and anything
    /// ahead of us is forgotten — like every other browser.
    pub fn visit(&mut self, url: &str) {
        if let Some(current) = self.current.take() {
            self.back.push(current);
        }
        self.forward.clear();
        self.current = Some(url.to_string());
    }

    /// One step back. Returns the page we land on, or nothing if there is none.
    pub fn back(&mut self) -> Option<&str> {
        let prev = self.back.pop()?;
        if let Some(current) = self.current.take() {
            self.forward.push(current);
        }
        self.current = Some(prev);
        self.current.as_deref()
    }

    /// One step forward. Returns the page we land on, or nothing if there is none.
    pub fn forward(&mut self) -> Option<&str> {
        let next = self.forward.pop()?;
        if let Some(current) = self.current.take() {
            self.back.push(current);
        }
        self.current = Some(next);
        self.current.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_empty() {
        let history = History::new();
        assert_eq!(history.current(), None);
        assert!(!history.can_go_back());
        assert!(!history.can_go_forward());
    }

    #[test]
    fn visit_sets_the_current_page() {
        let mut history = History::new();
        history.visit("http://example.com/");
        assert_eq!(history.current(), Some("http://example.com/"));
        assert!(!history.can_go_back());
    }

    #[test]
    fn back_and_forward_walk_the_stack() {
        let mut history = History::new();
        history.visit("http://a.test/");
        history.visit("http://b.test/");
        history.visit("http://c.test/");

        assert_eq!(history.back(), Some("http://b.test/"));
        assert_eq!(history.back(), Some("http://a.test/"));
        assert_eq!(history.back(), None);
        assert_eq!(history.current(), Some("http://a.test/"));

        assert_eq!(history.forward(), Some("http://b.test/"));
        assert_eq!(history.forward(), Some("http://c.test/"));
        assert_eq!(history.forward(), None);
        assert_eq!(history.current(), Some("http://c.test/"));
    }

    #[test]
    fn visiting_a_new_page_forgets_what_was_ahead() {
        let mut history = History::new();
        history.visit("http://a.test/");
        history.visit("http://b.test/");
        history.back();
        assert!(history.can_go_forward());

        history.visit("http://c.test/");
        assert_eq!(history.current(), Some("http://c.test/"));
        assert!(!history.can_go_forward());
        assert!(history.can_go_back());
    }

    #[test]
    fn back_on_a_single_page_does_nothing() {
        let mut history = History::new();
        history.visit("http://a.test/");
        assert_eq!(history.back(), None);
        assert_eq!(history.current(), Some("http://a.test/"));
    }
}
