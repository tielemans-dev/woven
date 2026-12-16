use super::*;
use sha2::{Digest, Sha256};
use std::time::Instant;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Source {
    #[default]
    Page,
    Search,
    Lasso,
}

impl Source {
    pub(super) fn is_page(&self) -> bool {
        *self == Self::Page
    }
}

pub(super) struct Search {
    tab: u64,
    space: u64,
    submitted: Instant,
    fingerprint: [u8; 32],
}

fn fingerprint(url: &str, text: &str) -> [u8; 32] {
    Sha256::new()
        .chain_update(url)
        .chain_update([0])
        .chain_update(text)
        .finalize()
        .into()
}

fn eligible(text: &str) -> bool {
    text.len() <= 512
        && text.chars().any(char::is_alphabetic)
        && !text.contains(['@', '=', '\\', '\0'])
        && !text.contains("://")
        && !text.split(|c: char| !c.is_alphanumeric()).any(|part| {
            matches!(
                part.to_ascii_lowercase().as_str(),
                "cvv" | "cvc" | "pin" | "passcode"
            )
        })
        && !text
            .split_whitespace()
            .any(|v| v.len() >= 32 && v.is_ascii())
        && text.chars().filter(|c| c.is_numeric()).count() < 5
        && !protected(text)
        && !crate::agents::snapshots::private_copy(text)
        && crate::agents::check_shared_text(text).is_ok()
}

impl Timeline {
    pub(in crate::agents) fn check_submission(&mut self, current: impl FnOnce() -> u64) {
        if self.search.as_ref().is_some_and(|s| s.space != current()) {
            self.search = None;
        }
    }

    pub(in crate::agents) fn forget_search(&mut self, tab: u64) {
        if self.search.as_ref().is_some_and(|s| s.tab == tab) {
            self.search = None;
        }
    }

    pub(super) fn take_search(&mut self, tab: u64, url: &str) -> Option<String> {
        if self.search.as_ref()?.tab != tab {
            return None;
        }
        let pending = self.search.take()?;
        if pending.submitted.elapsed() > Duration::from_secs(30) || url.len() > 4096 {
            return None;
        }
        Url::parse(url)
            .ok()?
            .query_pairs()
            .find_map(|(name, value)| {
                (matches!(
                    name.as_ref(),
                    "q" | "query" | "text" | "p" | "wd" | "search"
                ) && fingerprint(url, &value) == pending.fingerprint)
                    .then(|| value.into_owned())
            })
    }
}

pub(crate) struct OcrPermit {
    store: std::sync::Weak<Mutex<Writer>>,
    generation: u64,
    focus: u64,
    tab: u64,
    url: String,
}

impl Agents {
    pub fn recording_searches(&self) -> bool {
        self.timeline.open.as_ref().is_some_and(|a| a.data.searches) && self.timeline.recording()
    }

    pub fn submitted_search(&mut self, space: u64, tab: u64, url: &str, text: &str) {
        self.timeline.search = None;
        if !self.recording_searches()
            || self.browser.front_space() != space
            || tab == 0
            || self.held.contains_key(&tab)
            || self.in_field.contains(&tab)
            || url.len() > 4096
            || !eligible(text)
        {
            return;
        }
        let Some(active) = &self.timeline.open else {
            return;
        };
        let Ok(host) = site(url) else { return };
        if self.library_profile(space).as_ref() != Ok(&active.profile)
            || !active.data.allows(&host)
            || !self.listable(&active.profile, url)
        {
            return;
        }
        self.timeline.search = Some(Search {
            tab,
            space,
            submitted: Instant::now(),
            fingerprint: fingerprint(url, text),
        });
    }

    pub(crate) fn ocr_permit(&self, tab: u64, cx: &App) -> Option<OcrPermit> {
        let active = self.timeline.open.as_ref().filter(|a| a.data.ocr)?;
        let url = self.browser.tab(tab, cx).url.to_string();
        self.allowed_history(tab, false, &url, cx).ok()?;
        Some(OcrPermit {
            store: Arc::downgrade(&active.store),
            generation: active.generation,
            focus: self.timeline.focus,
            tab,
            url,
        })
    }

    pub(crate) fn check_ocr(&self, key: &OcrPermit, cx: &App) -> Result<String, Error> {
        let active = self.timeline.open.as_ref().ok_or(INACTIVE)?;
        if !active.data.ocr
            || key.generation != active.generation
            || key.focus != self.timeline.focus
            || !key.store.ptr_eq(&Arc::downgrade(&active.store))
        {
            return Err(CHANGED);
        }
        self.allowed_history(key.tab, false, &key.url, cx)
    }

    pub(crate) fn save_ocr(
        &mut self,
        key: &OcrPermit,
        text: String,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let host = self.check_ocr(key, cx)?;
        OcrPermit::check_text(&text)?;
        let active = self.timeline.open.as_mut().ok_or(INACTIVE)?;
        active
            .data
            .add_visit(key.tab, host, Utc::now().timestamp(), Source::Lasso, text);
        self.persist_history(cx);
        Ok(())
    }
}

impl OcrPermit {
    pub(crate) fn check_text(text: &str) -> Result<(), Error> {
        if text.trim().is_empty() || text.chars().count() > 200 || text.lines().count() > 6 {
            return Err("Select up to six short lines of text to review.");
        }
        eligible(text)
            .then_some(())
            .ok_or("This selection may contain private information.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_codes_links_payment_details_or_hidden_text_in_extra_entries() {
        for value in [
            "1234",
            "３７５",
            "enter PIN 2781",
            "CVV 234",
            "Passcode 1234",
            "page\u{202e}type",
            "https://example.test",
            "login now",
            "session=abc",
            "search /home/guest/papers",
            "verification code ５ ３ ２ ８",
            "my private info jane@example.test",
        ] {
            assert!(!eligible(value));
        }
        assert!(eligible("A map of the 2024 walking trails"));
        assert!(eligible("ノートのまとめ"));
        assert!(OcrPermit::check_text(&"line\n".repeat(7)).is_err());
        assert!(OcrPermit::check_text(&"文".repeat(201)).is_err());
    }

    #[test]
    fn a_search_match_expires_and_cannot_follow_a_redirect() {
        let url = "https://search.example.org/?q=spring+notes";
        let search = || Search {
            tab: 8,
            space: 2,
            submitted: Instant::now(),
            fingerprint: fingerprint(url, "spring notes"),
        };
        let mut t = Timeline::default();
        t.search = Some(search());
        assert_eq!(t.take_search(10, url), None);
        assert_eq!(t.take_search(8, url).as_deref(), Some("spring notes"));
        assert!(t.take_search(8, url).is_none());
        t.search = Some(search());
        assert!(
            t.take_search(8, "https://search.example.org/?q=spring+notes&via=other")
                .is_none()
        );
        assert!(t.take_search(8, url).is_none());
        let mut late = search();
        late.submitted -= Duration::from_secs(31);
        t.search = Some(late);
        assert_eq!(t.take_search(8, url), None);
    }
}
