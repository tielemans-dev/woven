use std::collections::HashMap;

#[derive(Default)]
struct Page {
    marked: bool,
    fresh: bool,
    url: Option<String>,
    loading: bool,
    entered: Option<Vec<String>>,
    user: bool,
}

pub struct Edits<'a> {
    pub agent: Option<&'a [String]>,
    pub user: bool,
}

impl Edits<'_> {
    pub fn any(&self) -> bool {
        self.agent.is_some() || self.user
    }
}

#[derive(Default)]
pub struct Unkept {
    pages: HashMap<u64, Page>,
}

impl Unkept {
    pub fn mark(&mut self, tab: u64) {
        let page = self.pages.entry(tab).or_default();
        page.marked = true;
        page.fresh = false;
    }

    pub fn entered(&mut self, tab: u64, what: &str) {
        let entered = self
            .pages
            .entry(tab)
            .or_default()
            .entered
            .get_or_insert_default();
        if !what.is_empty() && !entered.iter().any(|seen| seen == what) {
            entered.push(what.into());
        }
    }

    pub fn user_had(&mut self, tab: u64) {
        self.pages.entry(tab).or_default().user = true;
    }

    pub fn edits(&self, tab: u64) -> Edits<'_> {
        let page = self.pages.get(&tab);
        Edits {
            agent: page.and_then(|page| page.entered.as_deref()),
            user: page.is_some_and(|page| page.user),
        }
    }

    pub fn state(&mut self, tab: u64, url: &str, loading: bool, holding: bool) {
        let Some(page) = self.pages.get_mut(&tab) else {
            return;
        };
        if page.url.as_deref() != Some(url) {
            page.url = Some(url.into());
            page.marked = true;
            if !loading {
                page.fresh = false;
            }
        }
        if loading && !page.loading && !holding {
            page.fresh = true;
        }
        page.loading = loading;
    }

    pub fn loaded(&mut self, tab: u64, holding: bool) {
        let Some(page) = self.pages.get_mut(&tab) else {
            return;
        };
        if page.fresh && !holding {
            page.marked = false;
            page.entered = None;
            page.user = false;
        }
        page.fresh = false;
    }

    pub fn closed(&mut self, tab: u64) {
        self.pages.remove(&tab);
    }

    pub fn marked(&self, tab: u64) -> bool {
        self.pages.get(&tab).is_some_and(|page| page.marked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: u64 = 7;

    fn held_then_loaded() -> Unkept {
        let mut unkept = Unkept::default();
        unkept.state(TAB, "https://shop.example/basket", false, false);
        unkept.mark(TAB);
        assert!(unkept.marked(TAB));
        unkept.state(TAB, "https://shop.example/basket", false, false);
        assert!(unkept.marked(TAB), "letting go is no new document");
        unkept.state(TAB, "https://shop.example/basket", true, false);
        unkept.state(TAB, "https://shop.example/paid", true, false);
        unkept.state(TAB, "https://shop.example/paid", false, false);
        unkept.loaded(TAB, false);
        unkept
    }

    #[test]
    fn a_page_no_one_held_keeps_its_picture() {
        let mut unkept = Unkept::default();
        unkept.state(TAB, "https://shop.example/", true, false);
        unkept.loaded(TAB, false);
        unkept.state(TAB, "https://shop.example/#top", false, false);
        assert!(!unkept.marked(TAB));
    }

    #[test]
    fn a_new_document_after_the_hold_keeps_its_picture() {
        assert!(!held_then_loaded().marked(TAB));
    }

    #[test]
    fn a_same_document_navigation_keeps_the_mark() {
        let mut unkept = Unkept::default();
        unkept.state(TAB, "https://shop.example/basket", false, false);
        unkept.mark(TAB);
        unkept.state(TAB, "https://shop.example/basket#pay", false, false);
        unkept.state(TAB, "https://shop.example/pay", false, false);
        assert!(unkept.marked(TAB));
        unkept.state(TAB, "https://shop.example/pay", true, false);
        unkept.state(TAB, "https://shop.example/thanks", true, false);
        unkept.loaded(TAB, false);
        assert!(!unkept.marked(TAB));
    }

    #[test]
    fn a_page_brought_back_without_a_load_is_marked_again() {
        let mut unkept = held_then_loaded();
        unkept.state(TAB, "https://shop.example/basket", false, false);
        assert!(unkept.marked(TAB));
    }

    #[test]
    fn the_held_documents_own_load_clears_nothing() {
        let mut unkept = Unkept::default();
        unkept.state(TAB, "https://shop.example/basket", true, false);
        unkept.mark(TAB);
        unkept.loaded(TAB, false);
        assert!(unkept.marked(TAB));
        unkept.state(TAB, "https://shop.example/basket", false, true);
        unkept.state(TAB, "https://shop.example/basket", true, true);
        unkept.state(TAB, "https://shop.example/paid", true, true);
        unkept.loaded(TAB, true);
        assert!(unkept.marked(TAB));
    }

    #[test]
    fn a_load_with_no_document_clears_nothing() {
        let mut unkept = Unkept::default();
        unkept.state(TAB, "https://shop.example/basket", false, false);
        unkept.mark(TAB);
        unkept.state(TAB, "https://shop.example/basket", true, false);
        unkept.state(TAB, "https://shop.example/basket", false, false);
        assert!(unkept.marked(TAB));
    }

    #[test]
    fn edits_end_with_the_document_they_were_made_in() {
        let mut unkept = Unkept::default();
        unkept.state(TAB, "https://shop.example/form", false, false);
        assert!(!unkept.edits(TAB).any());
        unkept.entered(TAB, "textbox Name");
        unkept.entered(TAB, "textbox Name");
        unkept.entered(TAB, "");
        assert_eq!(
            unkept.edits(TAB).agent,
            Some(&["textbox Name".to_string()][..])
        );
        unkept.state(TAB, "https://shop.example/form", false, false);
        assert!(unkept.edits(TAB).any(), "no new document");
        unkept.state(TAB, "https://shop.example/paid", true, false);
        unkept.loaded(TAB, false);
        assert!(!unkept.edits(TAB).any());
    }

    #[test]
    fn the_users_hold_is_kept_until_a_document_loads_after_it() {
        let mut unkept = Unkept::default();
        unkept.user_had(TAB);
        assert!(unkept.edits(TAB).user);
        unkept.state(TAB, "https://shop.example/a", false, true);
        unkept.state(TAB, "https://shop.example/a", true, true);
        unkept.loaded(TAB, true);
        assert!(unkept.edits(TAB).user, "the held document's own load");
        unkept.state(TAB, "https://shop.example/b", false, false);
        unkept.state(TAB, "https://shop.example/c", true, false);
        unkept.loaded(TAB, false);
        assert!(!unkept.edits(TAB).user);
    }

    #[test]
    fn a_closed_tab_is_forgotten() {
        let mut unkept = Unkept::default();
        unkept.mark(TAB);
        unkept.closed(TAB);
        assert!(!unkept.marked(TAB));
        assert!(unkept.pages.is_empty());
    }
}
