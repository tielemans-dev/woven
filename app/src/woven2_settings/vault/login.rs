use super::*;
use crate::{
    agents::{tool_policy::LoginRequest, vaults::Login},
    local_store::Version,
};

const STALE: Error =
    "The sign-in request or vault changed. No login was sent. Check the current page and request.";

pub(super) struct Choice {
    pub(super) request: LoginRequest,
    item: u64,
    version: Version,
}

impl Item {
    pub(super) fn matches_site(&self, origin: &str) -> bool {
        self.kind == Kind::Login
            && !self.account.trim().is_empty()
            && !self.account.contains(['\0', '\n', '\r'])
            && !self.value.is_empty()
            && !self.value.contains(['\0', '\n', '\r'])
            && extras::origin(&self.fields) == Some(origin)
    }
}

impl Choice {
    pub(super) fn check<'a>(&self, session: &'a Session) -> Result<&'a Item, Error> {
        if session.store.version().as_ref() != Some(&self.version) {
            return Err(STALE);
        }
        session
            .data
            .items
            .iter()
            .find(|i| i.id == self.item && i.matches_site(&self.request.origin))
            .ok_or(STALE)
    }

    pub(super) fn unlock(&self, t: &'static Theme, cx: &Context<VaultView>) -> AnyElement {
        panel(t)
            .child(title(format!("Unlock again for {}", self.request.origin)))
            .child(note(
                t,
                format!("{} · Tab {}", self.request.source, self.request.tab),
            ))
            .child(note(
                t,
                "You’ll confirm the account and site before signing in.",
            ))
            .child(
                button("vault-login-cancel", t, "Decline", Weight::Plain)
                    .on_press(cx.listener(|me, _, _, cx| me.close(cx))),
            )
            .into_any_element()
    }

    pub(super) fn review(
        &self,
        t: &'static Theme,
        s: &Session,
        cx: &Context<VaultView>,
    ) -> AnyElement {
        let Ok(item) = self.check(s) else {
            return note(t, STALE).into_any_element();
        };
        let request = &self.request;
        let id = request.id;
        let item_id = item.id;
        panel(t)
            .child(title(format!("Sign in once at {}?",request.origin)))
            .child(note(t,format!("{} · Tab {}", request.source, request.tab)))
            .child(title(item.label.clone()))
            .child(note(t,item.account.clone()))
            .child(note(t,"The browser will fill and submit this login only on the approved page. The agent can use the signed-in page. It won’t receive the password or any other vault item."))
            .child(line().flex_wrap().justify_end()
                .child(button("vault-login-decline",t,"Decline",Weight::Plain)
                    .on_press(cx.listener(|me,_,_,cx|me.close(cx))))
                .child(button("vault-login-confirm",t,"Sign in once",Weight::Quiet)
                    .on_press(cx.listener(move|me,_,_,cx|me.submit_login(id,item_id,cx)))))
            .into_any_element()
    }
}

impl VaultView {
    pub(super) fn site_filter(
        &self,
        t: &'static Theme,
        s: &Session,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !s.filter.read(cx).text().is_empty() || s.filter.read(cx).composing() {
            return None;
        }
        let origin = self.services.app.vault_origin(cx)?;
        if !s
            .data
            .items
            .iter()
            .any(|i| i.group == s.group && i.matches_site(&origin))
        {
            return None;
        }
        Some(
            button("vault-current-site", t, "Current site", Weight::Plain)
                .on_press(cx.listener(move |me, _, window, cx| {
                    if me.services.app.vault_origin(cx).as_ref() != Some(&origin) {
                        me.error = Some("The current site changed. Check the tab and try again.");
                        cx.notify();
                        return;
                    }
                    me.change(cx, |session, cx| {
                        if session.filter.read(cx).composing()
                            || !session.filter.read(cx).text().is_empty()
                        {
                            return Ok(());
                        }
                        session.clear();
                        fill(&session.filter, &origin, window, cx);
                        Ok(())
                    })
                }))
                .into_any_element(),
        )
    }

    pub(super) fn check_login(&self, request: &LoginRequest, cx: &App) -> Result<(), Error> {
        let space = self.services.app.front_space(cx);
        if request.space != space
            || self.profile(cx)? != self.owner
            || !agents::global(cx).is_some_and(|a| a.read(cx).vault_login_current(request, cx))
        {
            return Err(STALE);
        }
        Ok(())
    }

    fn choose_login(&mut self, request: LoginRequest, id: u64, cx: &mut Context<Self>) {
        let chosen = self.profile(cx).and_then(|profile| {
            if profile != self.owner
                || self.services.app.front_space(cx) != request.space
                || self.login.is_some()
            {
                return Err(STALE);
            }
            let s = self.session.as_ref().ok_or(STALE)?;
            let choice = Choice {
                request,
                item: id,
                version: s.store.version().ok_or(STALE)?,
            };
            choice.check(s)?;
            agents::global(cx)
                .ok_or(STALE)?
                .update(cx, |v, cx| v.reserve_vault_login(&choice.request, cx))?;
            Ok(choice)
        });
        match chosen {
            Ok(choice) => {
                self.close(cx);
                self.login = Some(choice);
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    fn submit_login(&mut self, id: u64, item_id: u64, cx: &mut Context<Self>) {
        let Some(choice) = self
            .login
            .as_ref()
            .filter(|c| c.request.id == id && c.item == item_id)
        else {
            return;
        };
        let result = self.check_login(&choice.request, cx).and_then(|_| {
            let item = choice.check(self.session.as_ref().ok_or(STALE)?)?;
            if !choice.version.current() {
                return Err(STALE);
            }
            let login = Login {
                username: item.account.clone().into(),
                password: item.value.clone().into(),
            };
            agents::global(cx)
                .ok_or(STALE)?
                .update(cx, |v, cx| v.use_vault_login(&choice.request, login, cx))
        });
        if result.is_ok() {
            self.login = None;
        }
        self.close(cx);
        self.error = result.err();
        cx.notify();
    }

    pub(super) fn login_requests(
        &self,
        t: &'static Theme,
        s: &Session,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(agents) = agents::global(cx) else {
            return vec![];
        };
        let space = self.services.app.front_space(cx);
        let mut rows = Vec::new();
        for request in agents.read(cx).vault_requests(space, cx) {
            let id = request.id;
            let mut view=panel(t)
                .child(title(format!("Sign-in request · {}",request.origin)))
                .child(note(t,format!("{} · Tab {}", request.source, request.tab)))
                .child(note(t,"Choose a login in this vault. You’ll unlock again and confirm before signing in."))
                .child(button(("vault-login-deny",id as usize),t,"Decline",Weight::Plain)
                    .on_press(cx.listener(move|_,_,_,cx|{
                        if let Some(a)=agents::global(cx){
                            a.update(cx,|v,cx|v.answer_tool_in(space,id,false,cx));
                        }
                    })));
            let filter = s.filter.read(cx).text().trim().to_lowercase();
            let mut candidates = s
                .data
                .items
                .iter()
                .filter(|i| {
                    i.group == s.group && i.matches_site(&request.origin) && i.found_by(&filter)
                })
                .peekable();
            if candidates.peek().is_none() {
                view=view.child(note(t,"No matching login here. Check the selected vault, search and Website field, or sign in on the page yourself."));
            }
            let mut list = div()
                .id(("vault-login-choices", id as usize))
                .flex()
                .flex_col()
                .max_h(px(190.))
                .overflow_y_scroll();
            for item in candidates {
                let item_id = item.id;
                let request = request.clone();
                list = list.child(
                    line()
                        .flex_none()
                        .flex_wrap()
                        .child(title(item.label.clone()))
                        .child(note(t, item.account.clone()))
                        .child(
                            button(
                                ("vault-login-select", item_id as usize),
                                t,
                                "Review login",
                                Weight::Quiet,
                            )
                            .on_press(cx.listener(
                                move |me, _, _, cx| me.choose_login(request.clone(), item_id, cx),
                            )),
                        ),
                );
            }
            rows.push(view.child(list).into_any_element());
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(website: &str) -> Item {
        serde_json::from_value(serde_json::json!({
            "id":2,"group":1,"kind":"login","label":"Orchard","account":"Example",
            "value":"fixture","fields":[{"name":"Website","value":website,"private":false}]
        }))
        .unwrap()
    }
    #[test]
    fn only_a_login_with_an_explicit_exact_plain_https_origin_can_be_selected() {
        let origin = "https://orchard.example.test";
        for site in [origin, "https://orchard.example.test/"] {
            assert!(item(site).matches_site(origin));
            assert!(item(site).found_by(origin));
            assert!(item(site).found_by("orchard"));
            assert!(item(site).found_by("https://orchard.example.test/"));
        }
        for site in [
            "http://orchard.example.test",
            "https://orchard.example.test.evil.test",
            "https://orchard.example.test:8443",
            "https://orchard.example.test/enter",
            "https://orchard.example.test?login=1",
            "https://user@orchard.example.test",
            "https://orchard.example.test#address",
            "https://orchard.example.test//",
        ] {
            assert!(!item(site).matches_site(origin));
            assert!(!item(site).found_by(origin));
        }
        let mut login = item(origin);
        login.label = "https://other.example.test".into();
        assert!(!login.found_by("https://other.example.test"));
        for kind in [Kind::Api, Kind::Note, Kind::Code, Kind::Identity] {
            login.kind = kind;
            assert!(!login.matches_site(origin));
        }
        login.kind = Kind::Login;
        login.fields = serde_json::from_value(
            serde_json::json!([{"name":"Website","value":origin,"private":true}]),
        )
        .unwrap();
        assert!(!login.matches_site(origin));
        let mut login = item(origin);
        login.account.clear();
        assert!(!login.matches_site(origin));
        login.account = "Example".into();
        login.value.push('\n');
        assert!(!login.matches_site(origin));
    }
}
