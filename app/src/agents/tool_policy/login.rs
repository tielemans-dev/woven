use super::super::{saved_logins::sign_in_act, vaults::Login};
use super::*;
use url::Url;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct LoginRequest {
    pub id: u64,
    pub source: String,
    pub origin: String,
    pub tab: u64,
    pub space: u64,
    field: i64,
    owner: String,
}

impl Agents {
    fn login_request(&self, pending: &Pending, space: u64, cx: &App) -> Option<LoginRequest> {
        let call = &pending.call;
        let [(tab, _, url)] = pending.targets.as_slice() else {
            return None;
        };
        if call.tool != tools::SIGN_IN
            || !matches!(pending.resume, Resume::Dispatch | Resume::Vault(_))
            || pending.when.elapsed() >= LIFETIME
            || !self.review_in(pending, space)
            || !self.may_call(&call.agent)
            || self.target_state(call, cx) != pending.targets
            || self.tool_policy.for_call(&call.tool)?.decision != Decision::Ask
        {
            return None;
        }
        let page = Url::parse(url).ok()?;
        if page.scheme() != "https"
            || !page.username().is_empty()
            || page.password().is_some()
            || page.host().is_none()
        {
            return None;
        }
        let act = sign_in_act(
            &call.agent,
            call.connection,
            call.id,
            *tab,
            call.reply.clone(),
        );
        let tier = self.entry_tier(&call.agent, call.connection, *tab);
        if self.may_sign_in(&act, cx).is_some()
            || !tier.allows(tier::Why::SignIn)
            || !tier.allows(self.sign_in_why(&act, &site(url), cx))
        {
            return None;
        }
        Some(LoginRequest {
            id: pending.review.id,
            source: pending.review.source.clone(),
            origin: page.origin().ascii_serialization(),
            tab: *tab,
            space,
            field: self.refs.get(tab)?.password_field()?,
            owner: pending.owner.clone()?,
        })
    }

    pub(crate) fn vault_requests(&self, space: u64, cx: &App) -> Vec<LoginRequest> {
        self.in_flight
            .approvals
            .iter()
            .filter(|p| matches!(p.resume, Resume::Dispatch))
            .filter_map(|pending| self.login_request(pending, space, cx))
            .collect()
    }

    pub(crate) fn reserve_vault_login(
        &mut self,
        request: &LoginRequest,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let Some(index) = self.in_flight.approvals.iter().position(|p| {
            p.review.id == request.id
                && matches!(p.resume, Resume::Dispatch)
                && self.browser.front_space() == request.space
                && self.login_request(p, request.space, cx).as_ref() == Some(request)
        }) else {
            return Err(CHANGED);
        };
        self.in_flight.approvals[index].resume = Resume::Vault(Box::new(request.clone()));
        cx.notify();
        Ok(())
    }

    fn reserved_login(&self, request: &LoginRequest) -> Option<&Pending> {
        self.in_flight
            .approvals
            .iter()
            .find(|p| matches!(&p.resume, Resume::Vault(saved) if saved.as_ref() == request))
    }

    pub(crate) fn vault_login_current(&self, request: &LoginRequest, cx: &App) -> bool {
        self.browser.front_space() == request.space
            && self
                .reserved_login(request)
                .is_some_and(|p| self.login_request(p, request.space, cx).as_ref() == Some(request))
    }

    pub(crate) fn decline_vault_login(&mut self, request: &LoginRequest, cx: &mut Context<Self>) {
        if self.reserved_login(request).is_some() {
            self.finish_tool(request.id, Some(DECLINED), cx);
        }
    }

    pub(crate) fn use_vault_login(
        &mut self,
        request: &LoginRequest,
        login: Login,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if !self.vault_login_current(request, cx) {
            return Err(CHANGED);
        }
        let given = login
            .given()
            .ok_or("This login cannot be used for sign-in.")?;
        let mut sent = false;
        self.finish_review(
            request.id,
            None,
            |agents, call, _, cx| {
                sent = agents.submit_chosen_login(call, (request.tab, request.field), &given, cx);
            },
            cx,
        );
        sent.then_some(()).ok_or(CHANGED)
    }
}
