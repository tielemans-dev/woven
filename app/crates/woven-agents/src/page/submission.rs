use super::{Element, FIELDS, Focus, Outline};

pub const UNVERIFIED_FORM: &str = "The page may submit changes.";

impl Outline {
    fn search_only(&self, control: &Element) -> bool {
        let search = |e: &Element| {
            e.role == "searchbox"
                || e.role == "textbox"
                    && matches!(
                        e.name.trim().to_lowercase().as_str(),
                        "search" | "find" | "filter" | "søg" | "suche" | "検索"
                    )
        };
        if control.form.is_none() {
            return search(control);
        }
        let mut found = false;
        for field in self.elements.iter().filter(|e| e.form == control.form) {
            if field.password || field.card == Some(true) || field.secret == Some(true) {
                return false;
            }
            if FIELDS.contains(&field.role.as_str()) {
                if !search(field) {
                    return false;
                }
                found = true;
            }
        }
        found
            && (search(control)
                || matches!(
                    control.name.trim().to_lowercase().as_str(),
                    "go" | "search" | "find" | "filter" | "søg" | "suche" | "検索"
                ))
    }

    pub fn unclear_activation(&self, target: &Element, edited: bool) -> bool {
        if !matches!(target.role.as_str(), "button" | "menuitem" | "popUpButton") {
            return false;
        }
        if target.form.is_some() {
            return !self.search_only(target);
        }
        let label = target.name.trim().to_lowercase();
        if matches!(
            label.as_str(),
            "submit"
                | "confirm changes"
                | "save changes"
                | "apply changes"
                | "complete transaction"
                | "confirm and continue"
                | "submit form"
                | "place request"
        ) {
            return true;
        }
        if !edited && !self.sends_message(None) && self.editors.is_empty() {
            return false;
        }
        !matches!(
            label.as_str(),
            "search"
                | "find"
                | "filter"
                | "søg"
                | "suche"
                | "検索"
                | "cancel"
                | "back"
                | "close"
                | "preview"
                | "show more"
                | "show less"
        )
    }

    pub fn unclear_key(&self, key: &str, typed: Option<&Element>, edited: bool) -> bool {
        if !matches!(key, "Enter" | "Space") {
            return false;
        }
        let field = match (typed, &self.focus) {
            (Some(t), _) | (None, Focus::On(t)) => t,
            (None, Focus::Page) => return false,
            (None, Focus::Unknown) => {
                return key == "Enter"
                    && (edited || self.elements.iter().any(|e| e.form.is_some()));
            }
        };
        if FIELDS.contains(&field.role.as_str()) {
            return key == "Enter"
                && !self.search_only(field)
                && (edited || field.form.is_some() || self.is_editor(field.node));
        }
        self.unclear_activation(field, edited)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn el(node: i64, role: &str, label: &str, form: Option<i64>) -> Element {
        Element {
            node,
            role: role.to_owned(),
            name: label.to_owned(),
            form,
            password: false,
            secret: Some(false),
            card: None,
            autofilled: Some(false),
        }
    }

    #[test]
    fn search_is_separate_from_a_form_with_unknown_submission_controls() {
        let note = el(1, "textbox", "Subject", Some(6));
        let send = el(2, "button", "次へ", Some(6));
        let search = el(3, "searchbox", "Find docs", Some(7));
        let go = el(4, "button", "Go", Some(7));
        let mut page = Outline {
            elements: vec![note.clone(), send.clone(), search.clone(), go.clone()],
            focus: Focus::On(send.clone()),
            ..Default::default()
        };
        assert!(page.unclear_activation(&send, false));
        assert!(page.unclear_key("Space", None, false));
        assert!(page.unclear_key("Enter", Some(&note), false));
        assert!(!page.unclear_key("Space", Some(&note), true));
        assert!(!page.unclear_key("Enter", Some(&search), true));
        assert!(!page.unclear_activation(&go, true));
        assert!(!page.unclear_activation(&note, true));
        assert!(!page.unclear_key("Tab", None, true));
        page.elements.push(el(5, "textbox", "Recipient", Some(7)));
        assert!(page.unclear_key("Enter", Some(&search), true));
        assert!(page.unclear_activation(&go, true));
        let unknown = el(9, "button", "", None);
        assert!(page.unclear_activation(&unknown, true));
        assert!(!page.unclear_activation(&el(10, "link", "More", None), true));
    }
}
