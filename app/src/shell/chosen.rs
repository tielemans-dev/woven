use gpui::{Context, SharedString};

use super::{Edit, NEW_FOLDER, Shell, What};

impl Shell {
    pub(super) fn choosable_rows(&self) -> Vec<u64> {
        let (pinned, today) = self.rows();
        let space = self.shown_space();
        let shut = |row: u64| space.is_some_and(|space| space.shut(row));
        let pinned = pinned.into_iter().filter(|&row| !shut(row));
        let line = |row: u64| space.is_some_and(|space| space.today_folder(row));
        pinned
            .chain(today.into_iter().filter(|&row| !line(row)))
            .collect()
    }

    pub(super) fn unchoose(&mut self, cx: &mut Context<Self>) -> bool {
        if self.chosen.is_empty() {
            return false;
        }
        self.chosen.clear();
        self.chosen_changed(cx);
        true
    }

    pub(super) fn keep_chosen(&mut self, cx: &mut Context<Self>) {
        if self.chosen.is_empty() {
            return;
        }
        let rows = self.choosable_rows();
        let before = self.chosen.len();
        self.chosen.retain(|row| rows.contains(row));
        if self.chosen.len() != before {
            self.chosen_changed(cx);
        }
    }

    pub(super) fn chosen_changed(&mut self, cx: &mut Context<Self>) {
        if self.chosen == [self.row_of(self.selected)] {
            self.chosen.clear();
        }
        let rows: Vec<String> = self.chosen_in_order().iter().map(u64::to_string).collect();
        log!("browser: chosen {}", rows.join(" "));
        cx.notify();
    }

    pub(super) fn chosen_in_order(&self) -> Vec<u64> {
        let space = self.shown_space();
        let in_chosen = |row: u64| {
            let mut folder = space.map_or(0, |space| space.folder_of(row));
            while folder != 0 && !self.chosen.contains(&folder) {
                folder = space.map_or(0, |space| space.folder_of(folder));
            }
            folder != 0
        };
        let rows = self.choosable_rows();
        rows.into_iter()
            .filter(|&row| self.chosen.contains(&row) && !in_chosen(row))
            .collect()
    }

    pub(super) fn chosen_tabs(&self) -> Vec<u64> {
        let rows = self.chosen_in_order();
        rows.into_iter()
            .filter(|&row| !self.is_folder(row))
            .collect()
    }

    fn tabs_of(&self, rows: &[u64]) -> Vec<u64> {
        (rows.iter())
            .flat_map(|&row| match self.is_folder(row) {
                true => self.folder_tabs(row),
                false => self.panes(row).to_vec(),
            })
            .collect()
    }

    pub(super) fn close_chosen(&mut self, cx: &mut Context<Self>) {
        let rows = self.chosen_tabs();
        let today = self.today();
        let tabs: Vec<u64> = (rows.iter().filter(|row| today.contains(row)))
            .flat_map(|&row| self.panes(row).into_iter().rev())
            .collect();
        let show = self.shown_among(&tabs);
        for &row in rows.iter().rev() {
            self.browser.close(row, true, &|tab| self.url(tab), cx);
        }
        self.chosen.clear();
        let what = if tabs.len() > 1 {
            What::CLOSE_TABS
        } else {
            What::CLOSE_TAB
        };
        self.keep(
            what,
            (!tabs.is_empty()).then_some(Edit::Reopen { tabs, show }),
            cx,
        );
    }

    pub(super) fn copy_chosen(&mut self, cx: &mut Context<Self>) {
        let rows = self.chosen_in_order();
        let tabs = self.tabs_of(&rows);
        let links: Vec<String> = (tabs.iter())
            .map(|&tab| self.copied_link(&self.url(tab)))
            .filter(|link| !link.is_empty())
            .collect();
        if !links.is_empty() {
            self.copy_from(&tabs, &links.join("\n"), "Copied URLs", cx);
        }
    }

    pub(super) fn chosen_pin(&self) -> bool {
        let today = self.today();
        self.chosen.iter().any(|row| today.contains(row))
    }

    pub(super) fn pin_chosen(&mut self, cx: &mut Context<Self>) {
        let pin = self.chosen_pin();
        let today = self.today();
        let mut rows: Vec<u64> = (self.chosen_tabs().into_iter())
            .filter(|row| today.contains(row) == pin)
            .collect();
        if !pin {
            rows.reverse();
        }
        let mut edits = Vec::new();
        for row in rows {
            edits.extend(self.put_back(row));
            self.browser.set_pinned(row, pin, cx);
        }
        let what = if pin {
            What::PIN_TABS
        } else {
            What::UNPIN_TABS
        };
        self.keep(what, (!edits.is_empty()).then_some(Edit::Many(edits)), cx);
    }

    pub(super) fn move_chosen_to_space(&mut self, space: u64, cx: &mut Context<Self>) {
        let today = self.today();
        let (today_rows, pinned): (Vec<u64>, Vec<u64>) = self
            .chosen_in_order()
            .into_iter()
            .partition(|row| today.contains(row));
        let mut edits = Vec::new();
        for row in pinned.into_iter().chain(today_rows.into_iter().rev()) {
            edits.extend(self.put_back(row));
            match self.is_folder(row) {
                true => self.browser.move_folder_to_space(row, space, cx),
                false => (self.browser).move_to_space(row, space, &|tab| self.url(tab), cx),
            }
        }
        self.unchoose(cx);
        self.keep(
            What::MOVE_TABS_TO_SPACE,
            (!edits.is_empty()).then_some(Edit::Many(edits)),
            cx,
        );
    }

    pub(super) fn folder_chosen(&mut self, cx: &mut Context<Self>) {
        self.add_to_new_folder(self.chosen_in_order(), cx);
    }

    pub(super) fn add_to_new_folder(&mut self, rows: Vec<u64>, cx: &mut Context<Self>) {
        let name = self.folder_name_for(&rows);
        let place = self.shown_space().and_then(|space| {
            let first = *rows.first()?;
            let parent = space.folder_of(first);
            let together =
                |row: &u64| space.pinned.contains(row) && space.folder_of(*row) == parent;
            let before = space.pinned.iter().take_while(|&&each| each != first);
            let index = before
                .filter(|&&each| space.folder_of(each) == parent)
                .count();
            rows.iter().all(together).then_some((parent, index))
        });
        let (parent, index) = place.unwrap_or((0, usize::MAX));
        let folder = self
            .browser
            .create_folder(self.space, &name, parent, index, cx);
        if folder == 0 {
            return;
        }
        let mut edits = vec![Edit::Delete(folder)];
        let mut index = 0;
        for row in rows {
            edits.extend(self.put_back(row));
            self.put_in_folder(row, folder, index, cx);
            index += self.panes(row).len();
        }
        self.unchoose(cx);
        self.keep(What::NEW_FOLDER, Some(Edit::Many(edits)), cx);
        self.name_folder(folder, name, cx);
    }

    pub(super) fn add_to_folder(&mut self, rows: Vec<u64>, folder: u64, cx: &mut Context<Self>) {
        let Some(space) = self.shown_space() else {
            return;
        };
        let moving: Vec<u64> = rows.iter().flat_map(|&row| self.panes(row)).collect();
        let held = |row: &&u64| space.folder_of(**row) == folder && !moving.contains(row);
        let mut index = space.pinned.iter().filter(held).count();
        let mut edits = Vec::new();
        let holds = |row: u64| {
            let mut inside = folder;
            while inside != 0 && inside != row {
                inside = space.folder_of(inside);
            }
            inside != 0
        };
        let rows: Vec<u64> = rows.into_iter().filter(|&row| !holds(row)).collect();
        for row in rows {
            edits.extend(self.put_back(row));
            self.put_in_folder(row, folder, index, cx);
            index += self.panes(row).len();
        }
        self.unchoose(cx);
        self.keep(
            What::MOVE_TAB,
            (!edits.is_empty()).then_some(Edit::Many(edits)),
            cx,
        );
    }

    fn put_in_folder(&mut self, row: u64, folder: u64, index: usize, cx: &mut Context<Self>) {
        match self.is_folder(row) {
            true => self.browser.move_folder(row, folder, index, cx),
            false => self.browser.move_tab(row, true, folder, index, cx),
        }
    }

    pub(super) fn folder_name_for(&self, rows: &[u64]) -> SharedString {
        let tabs: Vec<(SharedString, SharedString)> = (self.tabs_of(rows).into_iter())
            .map(|tab| (self.page(tab).url.clone(), self.title(tab)))
            .collect();
        let tabs = tabs
            .iter()
            .map(|(url, title)| (url.as_ref(), title.as_ref()));
        site_name(tabs).map_or_else(|| NEW_FOLDER.into(), Into::into)
    }
}

pub(super) fn site_name<'a>(tabs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<String> {
    let mut site: Option<String> = None;
    let mut titles = Vec::new();
    for (url, title) in tabs {
        let (scheme, rest) = url.split_once("://")?;
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        let host = &rest[..rest.find(['/', '?', '#', ':']).unwrap_or(rest.len())];
        let host = host.to_ascii_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
        if host.is_empty() || site.as_ref().is_some_and(|site| *site != host) {
            return None;
        }
        site = Some(host);
        titles.push(title);
    }
    let site = site?;
    let letters = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let labels: Vec<&str> = site.split('.').collect();
    let labels = &labels[..labels.len().saturating_sub(1)];
    let named = (titles.iter())
        .flat_map(|title| title.split(['-', '|', '·', '—', '–', ':', '•']))
        .map(str::trim)
        .find(|part| {
            !part.is_empty() && labels.iter().any(|label| letters(part) == letters(label))
        });
    Some(named.map_or(site.clone(), str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::site_name;

    #[test]
    fn a_folder_of_one_sites_tabs_is_named_for_it() {
        let github = [
            ("https://github.com/pulls", "Pull requests · GitHub"),
            (
                "https://www.github.com/zed-industries/zed",
                "GitHub - zed-industries/zed: Code",
            ),
        ];
        assert_eq!(site_name(github).as_deref(), Some("GitHub"));
        let docs = [("https://docs.github.com/en", "GitHub Docs")];
        assert_eq!(site_name(docs).as_deref(), Some("docs.github.com"));
        let example = [("https://example.com/", "Example Domain")];
        assert_eq!(site_name(example).as_deref(), Some("example.com"));
        let youtube = [
            ("https://www.youtube.com/watch?v=1", "A talk - YouTube"),
            ("https://youtube.com/", "YouTube"),
        ];
        assert_eq!(site_name(youtube).as_deref(), Some("YouTube"));
        let two = [
            ("https://github.com/", "GitHub"),
            ("https://example.com/", "Example"),
        ];
        assert_eq!(site_name(two), None);
        assert_eq!(site_name([("file:///tmp/notes.txt", "notes.txt")]), None);
        assert_eq!(site_name([]), None);
    }
}
