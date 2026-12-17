use super::{Agents, sign_in, site};
use futures::channel::oneshot;
use gpui::{App, Context};

pub(super) struct Read {
    pub(super) tab: u64,
    url: String,
    reply: oneshot::Sender<Result<String, &'static str>>,
}

const BLOCKED: &str = "This page is protected. Remove it to send your message.";
const STALE: &str = "A page changed or closed. Remove it and attach it again.";
const UNAVAILABLE: &str = "No readable text on this page. Remove it or try again after it loads.";

fn luhn(digits: &[u8]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            let d = u32::from(*d);
            if i % 2 == 1 {
                let x = d * 2;
                if x > 9 { x - 9 } else { x }
            } else {
                d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

fn flush(digits: &mut Vec<u8>) -> bool {
    let hit = (13..=19).contains(&digits.len()) && luhn(digits);
    digits.clear();
    hit
}

fn card_number(text: &str) -> bool {
    let mut digits = Vec::new();
    let mut last = ' ';
    for c in text.chars() {
        if let Some(d) = c.to_digit(10) {
            digits.push(d as u8);
        } else if !(matches!(c, ' ' | '-') && last.is_ascii_digit()) && flush(&mut digits) {
            return true;
        }
        last = c;
    }
    flush(&mut digits)
}

pub(super) fn password_continuation(rows: &[&str], at: usize) -> Option<usize> {
    let name = rows[at].trim().strip_suffix([':', '='])?.trim_end();
    if !matches!(
        name,
        "password"
            | "temporary password"
            | "passphrase"
            | "passwd"
            | "pin"
            | "passcode"
            | "security answer"
            | "secret"
            | "api key"
            | "api_key"
            | "api-key"
            | "access token"
            | "authorization"
            | "cookie"
            | "bearer"
    ) {
        return None;
    }
    rows[at + 1..]
        .iter()
        .position(|row| !row.trim().is_empty())
        .map(|next| at + 1 + next)
}

pub(super) fn code_end(rows: &[&str], at: usize) -> Option<usize> {
    let code = [
        "verification code",
        "recovery code",
        "security code",
        "login code",
        "sign-in code",
        "sign in code",
        "one-time",
        "one time code",
        "otp",
        "2fa",
        "two-factor",
        "authentication code",
        "confirmation code",
        "passcode",
        "your code",
    ];
    let row = rows[at];
    let start = code
        .iter()
        .filter_map(|&label| {
            if !matches!(label, "otp" | "2fa") {
                return row.find(label);
            }
            row.match_indices(label).find_map(|(i, _)| {
                (!row[..i].ends_with(char::is_alphabetic)
                    && !row[i + label.len()..].starts_with(char::is_alphabetic))
                .then_some(i)
            })
        })
        .min()?;
    let before = row[..start].chars().filter(|c| c.is_numeric()).count() >= 4;
    let mut digits = 0;
    let mut last_digit = at;
    let lines = std::iter::once(&row[start..]).chain(rows[at + 1..].iter().copied());
    for (offset, line) in lines.take(4).enumerate() {
        for c in line.chars() {
            if c.is_numeric() {
                digits += 1;
                last_digit = at + offset;
            } else if c != '-' && !c.is_whitespace() {
                if digits >= 4 {
                    return Some(last_digit);
                }
                digits = 0;
            }
        }
    }
    if digits >= 4 {
        Some(last_digit)
    } else {
        before.then_some(at)
    }
}

pub(crate) fn check_shared_text(text: &str) -> Result<(), &'static str> {
    let lower = text.to_lowercase();
    if lower.contains("private key-----") || lower.contains("-----begin openssh") {
        return Err("This text contains a private key and can’t be attached.");
    }
    let rows = lower.lines().collect::<Vec<_>>();
    for (at, row) in rows.iter().enumerate() {
        let row = row.trim();
        if password_continuation(&rows, at).is_some() {
            return Err("This text contains a password and can’t be attached.");
        }
        if let Some((name, value)) = row.split_once([':', '='])
            && matches!(
                name.trim(),
                "password"
                    | "passphrase"
                    | "passcode"
                    | "passwd"
                    | "pin"
                    | "temporary password"
                    | "security answer"
            )
            && !value.trim().is_empty()
        {
            return Err("This text contains a password and can’t be attached.");
        }
        if code_end(&rows, at).is_some() {
            return Err("This text contains a sign-in code and can’t be attached.");
        }
    }
    let token = [
        "token=",
        "access_token=",
        "auth=",
        "otp=",
        "magic=",
        "code=",
        "key=",
        "sig=",
        "signature=",
        "reset=",
    ];
    if lower
        .split(['?', '&'])
        .skip(1)
        .any(|part| token.iter().any(|t| part.starts_with(t)))
    {
        return Err("This text contains a sign-in or reset link and can’t be attached.");
    }
    let keys = [
        "sk-",
        "ghp_",
        "gho_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "akia",
        "aiza",
        "glpat-",
    ];
    if lower
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '(' | ')' | '<' | '>'))
        .any(|word| word.len() >= 20 && keys.iter().any(|k| word.starts_with(k)))
    {
        return Err("This text contains an access key and can’t be attached.");
    }
    if card_number(text) {
        return Err("This text contains a card number and can’t be attached.");
    }
    if text.chars().any(super::snapshots::hidden)
        || super::library::knowledge::sensitive(text)
        || super::request::sensitive_document(text)
    {
        return Err(
            "This selection may contain private credentials. Select only the text you want to share.",
        );
    }
    Ok(())
}

impl Agents {
    pub(crate) fn allows_selection(&self, tab: u64, space: u64, url: &str, pinned: &str) -> bool {
        if self.in_field.contains(&tab)
            || self.held.contains_key(&tab)
            || self.browser.tab_held(tab)
            || sign_in::quiet(tab)
            || super::off_limits(url, pinned).is_some()
        {
            return false;
        }
        let Ok(profile) = self.library_profile(space) else {
            return false;
        };
        let Ok(host) = super::timeline::site(url) else {
            return false;
        };
        !self.is_sensitive(&profile, &host) && self.fence_in(&profile, &host).is_none()
    }

    pub(crate) fn reference_allowed(&self, tab: u64, cx: &App) -> Result<(), &'static str> {
        if !self.threads() {
            return Err("Turn on tasks in Settings to use Ask.");
        }
        self.readable_tab(tab, cx)
    }

    pub(super) fn readable_tab(&self, tab: u64, cx: &App) -> Result<(), &'static str> {
        let home = self.browser.space_of(tab, cx);
        let current = self.browser.tab(tab, cx);
        if super::timeline::site(&current.url).is_err()
            || self.browser.private_space(home)
            || self.browser.off_limits(tab, cx).is_some()
            || self.tab_sensitive(tab, cx) != Some(false)
            || self.tab_fenced(tab, cx) != Some(false)
            || self.came_to(tab, cx).is_some()
            || self.held.contains_key(&tab)
            || self.browser.tab_held(tab)
            || sign_in::quiet(tab)
        {
            return Err(BLOCKED);
        }
        Ok(())
    }

    pub(crate) fn read_attachment(
        &mut self,
        tab: u64,
        cx: &mut Context<Self>,
    ) -> Result<oneshot::Receiver<Result<String, &'static str>>, &'static str> {
        self.reference_allowed(tab, cx)?;
        let url = self.browser.tab(tab, cx).url.to_string();
        let request = self.next_request;
        self.next_request += 1;
        let (reply, result) = oneshot::channel();
        self.in_flight
            .attached
            .insert(request, Read { tab, url, reply });
        self.browser.read_text(tab, request);
        Ok(result)
    }

    pub(super) fn finish_attachment(
        &mut self,
        read: Read,
        text: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let result = self.reference_allowed(read.tab, cx).and_then(|_| {
            if self.browser.tab(read.tab, cx).url.as_ref() != read.url {
                return Err(STALE);
            }
            let mut text = text.ok_or(UNAVAILABLE)?;
            text.retain(|c| !super::snapshots::hidden(c));
            if text.trim().is_empty() {
                return Err(UNAVAILABLE);
            }
            check_shared_text(&text)?;
            Ok(text)
        });
        self.note_page(
            "Ask",
            (0, read.tab),
            "Read attached page",
            &site(&read.url),
            result.as_ref().err().copied().unwrap_or(""),
        );
        _ = read.reply.send(result);
        cx.notify();
    }

    pub(crate) fn record_reference(&mut self, agent: &str, tab: u64, cx: &mut Context<Self>) {
        let host = site(&self.browser.tab(tab, cx).url);
        self.note_page(agent, (0, tab), "Shared page text", &host, "");
        cx.notify();
    }
}
