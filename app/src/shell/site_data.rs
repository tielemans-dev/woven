use super::Shell;
use crate::{dialog, site_controls::site_settings_url};
use gpui::{App, Context, SharedString};

#[derive(Clone, Copy)]
enum Clear {
    Cache,
    Cookies,
    All,
}

#[derive(Clone, Eq, PartialEq)]
struct Target {
    tab: u64,
    space: u64,
    profile: u64,
    private: bool,
    revision: u64,
    url: SharedString,
}
impl Shell {
    fn clear_target(&self, tab: u64) -> Option<Target> {
        if self.selected != tab || tab == 0 {
            return None;
        }
        let entry = self.tabs.get(&tab)?;
        let space = self.shown_space()?;
        if !space.agent.is_empty() || entry.page.unloaded {
            return None;
        }
        site_settings_url(&entry.page.url)?;
        Some(Target {
            tab,
            space: self.space,
            profile: space.profile,
            private: self.private,
            revision: entry.revision,
            url: entry.page.url.clone(),
        })
    }
    pub fn review_site_data(&self, tab: u64, cx: &mut Context<Self>) {
        self.ask_clear(tab, Clear::All, cx);
    }
    pub(super) fn review_refresh(&self, cookies: bool, cx: &mut Context<Self>) {
        self.ask_clear(
            self.selected,
            if cookies {
                Clear::Cookies
            } else {
                Clear::Cache
            },
            cx,
        );
    }
    fn ask_clear(&self, tab: u64, kind: Clear, cx: &mut Context<Self>) {
        let Some(target) = self.clear_target(tab) else {
            return;
        };
        let Some(domain) = self
            .browser
            .url_site(&target.url)
            .filter(|site| !site.is_empty())
        else {
            return;
        };
        let (category, effect) = match kind {
            Clear::Cache => (
                "cached files",
                "The site will download fresh files. Cookies and local storage stay in place.",
            ),
            Clear::Cookies => (
                "cookies",
                "You may be signed out. Local storage and cached files stay in place.",
            ),
            Clear::All => (
                "site data",
                "This removes cookies, offline data and cached files, and resets the site’s engine choice. You may be signed out.",
            ),
        };
        let applies = if target.private {
            "this private session"
        } else {
            "this profile on this device"
        };
        let also = if target.private {
            None
        } else {
            site_settings_url(&target.url).map(|url| {
                let weak = cx.weak_entity();
                let original = target.clone();
                let show: Box<dyn FnOnce(&mut App)> = Box::new(move |cx| {
                    _ = weak.update(cx, |v, cx| {
                        if v.clear_target(tab).as_ref() == Some(&original) {
                            v.browser.open_page(&url, cx);
                        }
                    });
                });
                ("Site usage…".into(), show)
            })
        };
        let question=dialog::Question{
            message:format!("Clear {category} for {domain}?").into(),
            detail:format!("{effect} This includes subdomains in {applies}. The tab will reload. Other devices keep their data.").into(),
            icon:None,list:Vec::new(),action:"Clear".into(),cancel:"Cancel".into(),tone:dialog::Tone::Destructive,
            also,fields:Vec::new(),choice:None,check:None,on_return:dialog::Return::Cancel,
        };
        let weak = cx.weak_entity();
        self.browser.tell(
            question,
            Box::new(move |_, cx| {
                _ = weak.update(cx, |v, cx| {
                    if v.clear_target(tab).as_ref() != Some(&target) {
                        return v.notice("The page changed. Review its data again.", cx);
                    }
                    match kind {
                        Clear::All => v.browser.clear_site_data(tab, cx),
                        Clear::Cookies | Clear::Cache => {
                            v.browser
                                .clear_site(tab, matches!(kind, Clear::Cookies), cx)
                        }
                    }
                });
            }),
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{Folders, Page, recorder::Recorder};
    use gpui::{AppContext, TestAppContext};
    use std::rc::Rc;
    #[gpui::test]
    fn clearing_a_site_requires_an_unchanged_review(cx: &mut TestAppContext) {
        let host = Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        shell.update(cx, |v, cx| {
            v.set_spaces(
                vec![(1, "Home".into(), None, 1, "".into(), "".into(), "".into())],
                cx,
            );
            v.set_space(1, cx);
            v.set_tabs(
                1,
                Vec::new(),
                vec![11, 12],
                Vec::new(),
                Folders::default(),
                cx,
            );
            v.set_page(
                11,
                Page {
                    url: "https://shop.example.org/orders?private=fixture".into(),
                    ..Page::default()
                },
                cx,
            );
            v.set_selected(11, cx);
            v.review_site_data(11, cx);
        });
        assert_eq!(
            &*host.told.borrow(),
            &["Clear site data for example.org?: Clear / Cancel / Site usage…"]
        );
        assert!(!host.take().iter().any(|s| s.starts_with("clear site")));
        let stale = host.told_action.borrow_mut().take().unwrap();
        shell.update(cx, |v, cx| {
            v.set_page(
                11,
                Page {
                    url: "https://news.example.org/different".into(),
                    ..Page::default()
                },
                cx,
            )
        });
        cx.update(|cx| stale(Vec::new(), cx));
        assert!(!host.take().iter().any(|s| s.starts_with("clear site")));
        for (kind, what) in [
            (Clear::All, "data"),
            (Clear::Cookies, "cookies"),
            (Clear::Cache, "cache"),
        ] {
            shell.update(cx, |v, cx| v.ask_clear(11, kind, cx));
            let allow = host.told_action.borrow_mut().take().unwrap();
            assert!(host.take().is_empty());
            cx.update(|cx| allow(Vec::new(), cx));
            assert_eq!(host.take(), vec![format!("clear site {what} 11")]);
        }
        shell.update(cx, |v, cx| {
            v.review_site_data(12, cx);
            v.set_page(
                11,
                Page {
                    url: "chrome://settings/".into(),
                    ..Page::default()
                },
                cx,
            );
            v.review_site_data(11, cx);
        });
        assert!(host.told_action.borrow().is_none());
    }
}
