use super::*;
use crate::{
    agents::{local_access, snapshots::hidden},
    woven2_settings::panels::{field, theme},
};
use gpui::KeyDownEvent;
use url::Url;

const UNAVAILABLE: &str =
    "The page changed or its address is private. Take over the tab to continue.";
const INVALID: &str = "Enter a web address or search without credentials or hidden characters.";

pub(super) struct Edit {
    input: Entity<TextInput>,
    error: Option<&'static str>,
}

fn ordinary(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 8192
        && !value
            .chars()
            .any(|c| c.is_control() || hidden(c) || c == '\\')
        && local_access::safe(value)
}

fn shareable(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.has_host()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !ordinary(url)
    {
        return false;
    }
    let parts = [parsed.query(), parsed.fragment()];
    for segment in parts.into_iter().flatten() {
        for (name, value) in url::form_urlencoded::parse(segment.as_bytes()) {
            let lower = name.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "ticket"
                    | "code"
                    | "key"
                    | "sig"
                    | "signature"
                    | "state"
                    | "auth"
                    | "session"
                    | "sid"
                    | "csrf"
                    | "xsrf"
            ) || !ordinary(&format!("{name}={value}"))
            {
                return false;
            }
        }
    }
    true
}

fn destination(
    input: &str,
    resolve: impl FnOnce(&str) -> Option<String>,
) -> Result<String, &'static str> {
    let input = input.trim();
    if !ordinary(input) {
        return Err(INVALID);
    }
    if agents::non_web_address(input)
        || input.starts_with(['/', '~'])
        || input.starts_with("../")
        || input.starts_with("./")
        || input
            .split(['/', '?', '#'])
            .next()
            .is_some_and(|s| s.contains('@'))
    {
        return Err(INVALID);
    }
    if let Some((scheme, rest)) = input.split_once(':')
        && (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && (!rest.starts_with("//") || !shareable(input))
    {
        return Err(INVALID);
    }
    resolve(input).filter(|url| shareable(url)).ok_or(INVALID)
}

impl Composer {
    fn page_address(&self, control: &TabControl, cx: &App) -> Result<String, &'static str> {
        if !self.active
            || self.side_open()
            || self.menu.is_some()
            || self.agent.as_deref() != Some(control.agent())
            || self.space(cx) != Some(control.home())
        {
            return Err(UNAVAILABLE);
        }
        agents::global(cx)
            .and_then(|a| a.read(cx).preview_address(control, cx))
            .filter(|url| shareable(url))
            .ok_or(UNAVAILABLE)
    }

    fn edit_address(&mut self, control: &TabControl, window: &mut Window, cx: &mut Context<Self>) {
        let url = match self.page_address(control, cx) {
            Ok(url) => url,
            Err(why) => {
                self.notice = Some(why.into());
                cx.notify();
                return;
            }
        };
        if self
            .preview
            .as_ref()
            .is_some_and(|view| view.control != *control)
        {
            self.end_preview(cx);
        }
        if self.preview.is_none() {
            self.start_preview(control, false, window, cx);
        }
        let Some(view) = self
            .preview
            .as_mut()
            .filter(|view| view.control == *control)
        else {
            return;
        };
        let t = theme(window, cx);
        let input = cx.new(|cx| {
            let mut field = TextInput::new("Edit URL or search", cx).spoken("Edit URL or search");
            field.set_colors(
                rgba(t.ink2).into(),
                rgba(t.ink).into(),
                rgba(crate::tokens::desktop::SELECTION).into(),
            );
            field.reset(url.into(), window, cx);
            field
        });
        self.notice = None;
        self.focus = false;
        view.hover = false;
        view.tile.hide();
        window.focus(&input.focus_handle(cx), cx);
        view.edit = Some(Edit { input, error: None });
        cx.notify();
    }

    fn leave_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_preview(cx);
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    fn submit_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.preview.as_ref() else {
            return;
        };
        let Some(edit) = view.edit.as_ref() else {
            return;
        };
        if edit.input.read(cx).composing() {
            return;
        }
        let (Some(a), Some(shell)) = (agents::global(cx), self.owner.upgrade()) else {
            return;
        };
        let control = &view.control;
        if !window.is_visible()
            || !a.read(cx).preview_current(control, view.owner, cx)
            || self.page_address(control, cx).is_err()
        {
            self.notice = Some(UNAVAILABLE.into());
            self.leave_address(window, cx);
            return;
        }
        let target = destination(edit.input.read(cx).text(), |text| {
            shell.read(cx).browser.typed_url(text)
        });
        let url = match target {
            Ok(url) => url,
            Err(why) => {
                if let Some(edit) = self.preview.as_mut().and_then(|view| view.edit.as_mut()) {
                    edit.error = Some(why);
                }
                cx.notify();
                return;
            }
        };
        let held = a.update(cx, |a, cx| a.take_tab(control, control.home(), cx));
        self.end_preview(cx);
        match held {
            Ok(held) => self.open_controlled_tab(held, Some(url), cx),
            Err(why) => {
                self.notice = Some(why.into());
                self.focus = true;
                cx.notify();
            }
        }
    }

    pub(in crate::shell::ask) fn address_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(edit) = self.preview.as_ref().and_then(|view| view.edit.as_ref()) else {
            return false;
        };
        if !edit.input.focus_handle(cx).is_focused(window) {
            return false;
        }
        if edit.input.read(cx).composing() {
            return true;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.leave_address(window, cx),
            "enter" => self.submit_address(window, cx),
            _ => return true,
        }
        cx.stop_propagation();
        true
    }

    pub(super) fn address_row(
        &self,
        edit: &Edit,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut row=div().flex().flex_col().gap(px(5.))
            .child(field(t,"ask-page-address","Edit URL or search",&edit.input))
            .child(note(t,"You’ll take control of this tab. The task can’t see the new page until you give it back."));
        if let Some(why) = edit.error {
            row = row.child(note(t, why));
        }
        row.child(
            line()
                .flex_wrap()
                .child(
                    button("ask-page-cancel", t, "Cancel", Weight::Plain)
                        .on_press(cx.listener(|me, _, window, cx| me.leave_address(window, cx))),
                )
                .child(
                    button("ask-page-go", t, "Take over and go", Weight::Quiet)
                        .on_press(cx.listener(|me, _, window, cx| me.submit_address(window, cx))),
                ),
        )
        .into_any_element()
    }

    pub(super) fn address_actions(
        &self,
        actions: gpui::Div,
        control: &TabControl,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let copy = control.clone();
        let edit = control.clone();
        actions
            .child(
                button("ask-page-copy", t, "Copy full address", Weight::Plain).on_press(
                    cx.listener(move |me, _, _, cx| match me.page_address(&copy, cx) {
                        Ok(url) => {
                            _ = me
                                .owner
                                .update(cx, |shell, cx| shell.copy(&url, "Address copied", cx));
                        }
                        Err(why) => {
                            me.notice = Some(why.into());
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                button("ask-page-edit", t, "Edit URL or search", Weight::Plain)
                    .on_press(cx.listener(move |me, _, win, cx| me.edit_address(&edit, win, cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_ordinary_web_addresses_and_explicit_search_text_can_go_to_the_browser() {
        for value in [
            "https://example.test/plan?q=rose%20garden#layout",
            "http://127.0.0.1:8080/hello",
            "https://example.test/日本語",
        ] {
            assert!(shareable(value), "{value}");
            assert_eq!(destination(value, |s| Some(s.into())).unwrap(), value);
        }
        for value in [
            "",
            "file:///Users/me",
            "javascript:123",
            "../file.txt",
            "/Users/me/file.txt",
            "~/Desktop/report.doc",
            "//user:password@example.test",
            "data:text/html,test",
            "javascript:alert(1)",
            "https://a:b@example.test/",
            "http://name@example.test",
            "chrome://settings",
            "https://example.test/?code=123",
            "https://example.test/#access_token=hidden",
            "https://example.test/?%70assword=test",
            "https://example.test/?q=hello%0Athere",
            "https://example.test/\u{202e}no",
            "https://example.test/?ticket=a",
        ] {
            assert!(!shareable(value), "{value}");
            assert_eq!(
                destination(value, |_| panic!("{value}")),
                Err(INVALID),
                "{value}"
            );
        }
        assert_eq!(
            destination("  spring flowers  ", |s| {
                assert_eq!(s, "spring flowers");
                Some("https://search.test/?q=spring+flowers".into())
            }),
            Ok("https://search.test/?q=spring+flowers".into())
        );
        assert!(destination("localhost:9000/hello", |s| Some(format!("http://{s}"))).is_ok());
        assert_eq!(
            destination("a search", |_| Some("file:///private".into())),
            Err(INVALID)
        );
        assert_eq!(destination("a search", |_| None), Err(INVALID));
    }
}
