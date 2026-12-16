use crate::agents::connectors::{
    Auth, Server, Transport,
    protocol::{Remote, Session, client},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroizing;

type Error = &'static str;
const ADDRESS: Error = "Use a local address like http://127.0.0.1:3131/mcp (GBrain) or http://127.0.0.1:6767 (Supermemory), with its port.";
const SCOPE: Error = "Choose one source or namespace name: letters, digits, - or _.";
const TOKEN: Error = "Supply this session’s bearer token. It isn’t saved.";
const STOPPED: Error = "Stopped before the next request.";
const INVALID: Error = concat!(
    "The memory server returned a reply ",
    env!("PRODUCT_NAME"),
    " can’t read. Nothing changed."
);
const LARGE: Error = "The memory server’s reply is too large to read safely.";
const REJECTED_KEY: Error =
    "Supermemory denied access. Reconnect with this server’s local API key.";
const LEAK: Error = "The reply was discarded because it included your token.";
const CHANGED: Error = "This page changed in GBrain since you reviewed it. Nothing was written. Check again to see the current text.";
const REFUSED: Error =
    "GBrain refused the change. Nothing was retried. Check again before editing.";
const PENDING: Error = "GBrain accepted the change but hasn’t committed it yet. Check it in GBrain before trying again.";
const CONFLICTS: [&str; 5] = [
    "revision_conflict",
    "source_changed",
    "page_identity_changed",
    "page_not_found",
    "not_found",
];
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const GBRAIN_PAGES: usize = 32;
const SUPERMEMORY_DOCUMENTS: usize = 100;
const MAX_TEXT: usize = super::super::MAX_BODY;
const MAX_TOTAL: usize = 2 * 1024 * 1024;
const SUPERMEMORY_REPLY: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Adapter {
    GBrain,
    Supermemory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Document {
    pub id: String,
    pub title: String,
    pub text: String,
    pub revision: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub documents: Vec<Document>,
    pub truncated: bool,
    pub skipped: usize,
}

fn safe(c: char) -> bool {
    !c.is_control()
        && !matches!(c,'\u{061c}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'..='\u{200f}'|'\u{feff}')
}
fn display(text: &str) -> String {
    text.chars()
        .filter(|c| matches!(c, '\n' | '\t') || safe(*c))
        .collect()
}
fn label(text: &str) -> String {
    text.chars()
        .filter(|c| safe(*c))
        .take(200)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(crate) fn address(kind: Adapter, input: &str) -> Result<String, Error> {
    let input = input.trim();
    if input.len() > 256
        || !input.chars().all(safe)
        || input.contains(['\\', '@'])
        || input.chars().any(char::is_whitespace)
    {
        return Err(ADDRESS);
    }
    let mut url = url::Url::parse(input).map_err(|_| ADDRESS)?;
    if url.scheme() != "http"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port().is_none_or(|p| p == 0)
    {
        return Err(ADDRESS);
    }
    match url.host() {
        Some(url::Host::Domain("localhost")) => {
            url.set_host(Some("127.0.0.1")).map_err(|_| ADDRESS)?
        }
        Some(url::Host::Ipv4(ip)) if ip == std::net::Ipv4Addr::LOCALHOST => {}
        Some(url::Host::Ipv6(ip)) if ip == std::net::Ipv6Addr::LOCALHOST => {}
        _ => return Err(ADDRESS),
    }
    match kind {
        Adapter::GBrain if url.path() == "/mcp" => Ok(url.into()),
        Adapter::Supermemory if url.path() == "/" => Ok(url.origin().ascii_serialization()),
        _ => Err(ADDRESS),
    }
}

pub(crate) fn valid_scope(input: &str) -> bool {
    input != "__all__"
        && (1..=64).contains(&input.len())
        && input
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && input
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(super) fn expired_credential(error: Error) -> bool {
    matches!(
        error,
        LEAK | REJECTED_KEY | crate::agents::connectors::protocol::DENIED
    )
}

pub(super) fn validate_edit(body: &str, token: &str) -> Result<(), Error> {
    if body.trim().is_empty() || body.len() > MAX_TEXT {
        return Err("Use Markdown up to 64 KB.");
    }
    if display(body) != body {
        return Err("Remove hidden or unsupported control characters before reviewing this page.");
    }
    if body.contains(token) || super::sensitive_note(body) {
        return Err("Remove credentials and other sensitive text before continuing.");
    }
    Ok(())
}

fn check(cancel: &AtomicBool) -> Result<(), Error> {
    if cancel.load(Ordering::Acquire) {
        Err(STOPPED)
    } else {
        Ok(())
    }
}
pub(super) fn inputs(kind: Adapter, addr: &str, scope: &str, token: &str) -> Result<(), Error> {
    if address(kind, addr).ok().as_deref() != Some(addr) {
        return Err(ADDRESS);
    }
    if !valid_scope(scope) {
        return Err(SCOPE);
    }
    if !(4..=4096).contains(&token.len()) || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(TOKEN);
    }
    Ok(())
}
fn leaks(snapshot: &Snapshot, token: &str) -> bool {
    snapshot.documents.iter().any(|d| {
        d.id.contains(token)
            || d.title.contains(token)
            || d.text.contains(token)
            || d.revision.as_deref().is_some_and(|r| r.contains(token))
    })
}

pub(crate) fn load(
    kind: Adapter,
    address: &str,
    scope: &str,
    token: &str,
    cancel: &AtomicBool,
) -> Result<Snapshot, Error> {
    check(cancel)?;
    inputs(kind, address, scope, token)?;
    let snapshot = match kind {
        Adapter::GBrain => gbrain::load(address, scope, token, cancel)?,
        Adapter::Supermemory => supermemory::load(address, scope, token, cancel)?,
    };
    if leaks(&snapshot, token) {
        return Err(LEAK);
    }
    Ok(snapshot)
}

pub(crate) fn replace(
    address: &str,
    scope: &str,
    token: &str,
    document: &Document,
    updated: &str,
    cancel: &AtomicBool,
) -> Result<(), Error> {
    check(cancel)?;
    inputs(Adapter::GBrain, address, scope, token)?;
    gbrain::replace(address, scope, token, document, updated, cancel)
}

mod gbrain {
    use super::*;

    struct Mcp<'a> {
        session: Remote<'a>,
        version: String,
        id: u32,
    }
    impl Mcp<'_> {
        fn call(
            &mut self,
            name: &str,
            args: Value,
            cancel: &AtomicBool,
        ) -> Result<Result<Value, Value>, Error> {
            check(cancel)?;
            self.id += 1;
            let id = self.id;
            let reply=self.session.exchange(Some(&self.version),Some(id),json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}}))?;
            let text = reply["content"]
                .as_array()
                .and_then(|parts| parts.first())
                .filter(|part| part["type"] == "text")
                .and_then(|part| part["text"].as_str());
            let parsed = text.and_then(|t| serde_json::from_str::<Value>(t).ok());
            if reply.get("isError").is_some_and(|v| v != false) {
                return Ok(Err(parsed.unwrap_or(Value::Null)));
            }
            parsed.map(Ok).ok_or(INVALID)
        }
    }
    fn open<'a>(
        server: &'a Server,
        auth: &'a Option<(String, Zeroizing<String>)>,
        cancel: &AtomicBool,
    ) -> Result<Mcp<'a>, Error> {
        let mut session = Remote::new(server, auth);
        check(cancel)?;
        let init=session.exchange(None,Some(1),json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":VERSIONS[0],"capabilities":{},"clientInfo":{"name":crate::product::PRODUCT,"version":env!("CARGO_PKG_VERSION")}}}))?;
        let version = init["protocolVersion"]
            .as_str()
            .filter(|v| VERSIONS.contains(v))
            .ok_or("This GBrain server didn’t offer a compatible MCP version.")?
            .to_owned();
        if !init["capabilities"]["tools"].is_object() {
            return Err("This GBrain server didn’t offer its page tools.");
        }
        check(cancel)?;
        session.exchange(
            Some(&version),
            None,
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        )?;
        Ok(Mcp {
            session,
            version,
            id: 1,
        })
    }
    fn connect(
        address: &str,
        token: &str,
    ) -> Result<(Server, Option<(String, Zeroizing<String>)>), Error> {
        let server = Server::new("GBrain", Transport::Http, address, Auth::Bearer)?;
        if server.address != address {
            return Err(ADDRESS);
        }
        Ok((
            server,
            Some((
                "Authorization".into(),
                Zeroizing::new(format!("Bearer {token}")),
            )),
        ))
    }
    fn slug(s: &str) -> bool {
        (1..=512).contains(&s.len())
            && s.chars().all(safe)
            && !s.starts_with(['/', '.', '_'])
            && !s
                .split('/')
                .any(|p| p.is_empty() || p.starts_with(['.', '_']))
    }
    fn revision(page: &Value) -> Option<&str> {
        page["revision"]
            .as_str()
            .filter(|r| (1..=256).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_graphic()))
    }
    fn readable<'v>(page: &'v Value, scope: &str, slug: &str) -> Option<(&'v str, &'v str)> {
        let held = [
            "resolved_slug",
            "quarantined",
            "deleted_at",
            "file_held",
            "fence_held",
            "content_flag",
            "error",
        ]
        .iter()
        .any(|k| !page[k].is_null());
        let private = page["frontmatter"]["visibility"] == "private"
            || page["frontmatter"]["sensitive"] == true;
        if held || private || page["slug"] != slug || page["source_id"] != scope {
            return None;
        }
        Some((
            revision(page)?,
            page["content"]
                .as_str()
                .filter(|c| c.len() <= MAX_TEXT && display(c) == *c)?,
        ))
    }

    pub(super) fn load(
        address: &str,
        scope: &str,
        token: &str,
        cancel: &AtomicBool,
    ) -> Result<Snapshot, Error> {
        let (server, auth) = connect(address, token)?;
        let mut mcp = open(&server, &auth, cancel)?;
        let rows=mcp.call("list_pages",json!({"source_id":scope,"limit":GBRAIN_PAGES+1,"sort":"updated_desc"}),cancel)?
            .map_err(|_|"GBrain refused to list this source. Check the source name and the token’s read access.")?;
        let rows = rows.as_array().ok_or(INVALID)?;
        let mut snapshot = Snapshot {
            truncated: rows.len() > GBRAIN_PAGES,
            ..Snapshot::default()
        };
        let mut total = 0;
        for row in rows.iter().take(GBRAIN_PAGES) {
            let Some(id) = row["slug"].as_str().filter(|s| slug(s)) else {
                snapshot.skipped += 1;
                continue;
            };
            if row["source_id"] != scope || !row["deleted_at"].is_null() {
                snapshot.skipped += 1;
                continue;
            }
            let Ok(page) = mcp.call(
                "get_page",
                json!({"slug":id,"source_id":scope,"include_content":true}),
                cancel,
            )?
            else {
                snapshot.skipped += 1;
                continue;
            };
            let Some((revision, content)) = readable(&page, scope, id) else {
                snapshot.skipped += 1;
                continue;
            };
            total += content.len();
            if total > MAX_TOTAL {
                snapshot.truncated = true;
                break;
            }
            let title = page["title"]
                .as_str()
                .map(label)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| id.to_owned());
            snapshot.documents.push(Document {
                id: id.into(),
                title,
                text: content.into(),
                revision: Some(revision.into()),
            });
        }
        check(cancel)?;
        Ok(snapshot)
    }

    pub(super) fn replace(
        address: &str,
        scope: &str,
        token: &str,
        document: &Document,
        updated: &str,
        cancel: &AtomicBool,
    ) -> Result<(), Error> {
        let expected = document
            .revision
            .as_deref()
            .filter(|r| (1..=256).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or("Check this page again before editing it.")?;
        if !slug(&document.id) {
            return Err(CHANGED);
        }
        validate_edit(updated, token)?;
        if updated == document.text {
            return Err("No changes to save.");
        }
        let (server, auth) = connect(address, token)?;
        let mut mcp = open(&server, &auth, cancel)?;
        let page = mcp
            .call(
                "get_page",
                json!({"slug":document.id,"source_id":scope,"include_content":true}),
                cancel,
            )?
            .map_err(|_| CHANGED)?;
        match readable(&page, scope, &document.id) {
            Some((revision, content)) if revision == expected && content == document.text => {}
            _ => return Err(CHANGED),
        }
        let reply=mcp.call("put_page",json!({"slug":document.id,"source_id":scope,"content":updated,"expected_revision":expected,"wait_ms":10000}),cancel)?;
        match reply {
            Ok(r) if r["state"] == "committed" => Ok(()),
            Ok(r) if r["status"] == "pending" => Err(PENDING),
            Ok(_) => Err(INVALID),
            Err(e) if e["code"] == "write_pending" || e["error"] == "write_pending" => Err(PENDING),
            Err(e)
                if CONFLICTS
                    .iter()
                    .any(|c| e["code"] == *c || e["error"] == *c) =>
            {
                Err(CHANGED)
            }
            Err(_) => Err(REFUSED),
        }
    }
}

mod supermemory {
    use super::*;

    pub(super) fn load(
        address: &str,
        scope: &str,
        token: &str,
        cancel: &AtomicBool,
    ) -> Result<Snapshot, Error> {
        let url = format!("{address}/ns/{scope}/list/documents?limit={SUPERMEMORY_DOCUMENTS}");
        let auth = Zeroizing::new(format!("Bearer {token}"));
        check(cancel)?;
        let mut res = client()
            .post(&url)
            .header("Authorization", auth.as_str())
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send(json!({"include":{"content":true}}).to_string())
            .map_err(
                |_| "Supermemory didn’t answer. Check the address and whether it is running.",
            )?;
        match res.status().as_u16() {
            200 => {}
            401 | 403 => return Err(REJECTED_KEY),
            300..=399 => return Err("Redirects are blocked. Use the server’s own local address."),
            404 | 405 => {
                return Err(
                    "This Supermemory server doesn’t offer document lists. Upgrade to supermemory-server 0.0.9 or later.",
                );
            }
            _ => return Err("Supermemory refused to list this namespace. Nothing was retried."),
        }
        let mime = res
            .headers()
            .get("Content-Type")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if mime != "application/json" {
            return Err(INVALID);
        }
        let mut body = Vec::new();
        res.body_mut()
            .as_reader()
            .take(SUPERMEMORY_REPLY + 1)
            .read_to_end(&mut body)
            .map_err(|_| INVALID)?;
        if body.len() as u64 > SUPERMEMORY_REPLY {
            return Err(LARGE);
        }
        check(cancel)?;
        let reply: Value = serde_json::from_slice(&body).map_err(|_| INVALID)?;
        if reply.get("namespace").is_some_and(|ns| ns != scope) {
            return Err(INVALID);
        }
        let items = reply["documents"].as_array().ok_or(INVALID)?;
        if items.len() > SUPERMEMORY_DOCUMENTS {
            return Err(INVALID);
        }
        let pages = &reply["pagination"];
        let more = pages["hasMore"] == true
            || pages["nextCursor"].as_str().is_some_and(|c| !c.is_empty())
            || pages["totalItems"]
                .as_u64()
                .is_some_and(|n| n > items.len() as u64);
        let mut snapshot = Snapshot {
            truncated: more,
            ..Snapshot::default()
        };
        let mut total = 0;
        for item in items {
            let id = item["id"].as_str().filter(|s| {
                (1..=256).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic())
            });
            let content = item["content"]
                .as_str()
                .filter(|c| !c.trim().is_empty() && c.len() <= MAX_TEXT);
            let (Some(id), Some(content)) = (id, content) else {
                snapshot.skipped += 1;
                continue;
            };
            if item["system"]["status"] != "done"
                || display(content) != content
                || [item, &item["system"]]
                    .iter()
                    .any(|part| part.get("namespace").is_some_and(|ns| ns != scope))
            {
                snapshot.skipped += 1;
                continue;
            }
            total += content.len();
            if total > MAX_TOTAL {
                snapshot.truncated = true;
                break;
            }
            let title = item["title"]
                .as_str()
                .map(label)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| id.to_owned());
            snapshot.documents.push(Document {
                id: id.into(),
                title,
                text: content.to_owned(),
                revision: None,
            });
        }
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests;
