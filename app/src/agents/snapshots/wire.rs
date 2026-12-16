use std::{io::Read, time::Duration};
use zeroize::Zeroizing;

pub(crate) type Error = &'static str;

pub(crate) const MAX_TEXT: usize = 512 * 1024;
const MAX_ADDRESS: usize = 512;
const MAX_TOKEN: usize = 4096;
const MIN_TOKEN: usize = 16;

pub(crate) const ADDRESS: Error =
    "Enter the text host’s folder address, like https://host/folder/.";
pub(crate) const SCHEME: Error =
    "Use an https:// address. Plain http works only for 127.0.0.1 or [::1].";
pub(crate) const EXTRAS: Error =
    "Remove any user name, password, ? query or # fragment from the address.";
pub(crate) const PATH: Error =
    "Use letters, digits, - . _ ~ and single slashes in the folder path. Omit . and .. segments.";
pub(crate) const LONG: Error = "That address is too long.";
pub(crate) const CANONICAL: Error = "Check the text host address again before sharing.";
pub(crate) const MIXED: Error =
    "The write and public addresses must both be local or both be remote.";
pub(crate) const BAD_ID: Error = "This snapshot link is invalid.";
pub(crate) const TOKEN: Error = "The text host token is missing or has unsupported characters.";
pub(crate) const EMPTY: Error = "There’s no text to share.";
pub(crate) const LARGE: Error = "Snapshots can be up to 512 KB of text.";
pub(crate) const UTF8: Error = "The snapshot isn’t valid UTF-8 text.";
pub(crate) const SECRET: Error =
    "The snapshot looks like it contains a credential. Remove it before sharing.";
pub(crate) const NETWORK: Error = "The text host didn’t answer. Nothing was shared.";
pub(crate) const DENIED: Error =
    "The text host refused the token. Check the token and its permissions.";
pub(crate) const REDIRECT: Error =
    "The text host tried to redirect. Check the address and try again.";
pub(crate) const EXISTS: Error =
    "A snapshot with this link already exists on the text host. Nothing was replaced.";
pub(crate) const REFUSED: Error = "The text host refused the snapshot. Nothing was shared.";
pub(crate) const UNSURE: Error =
    "The text host didn’t confirm the upload. Revoke it in Shared links in case it’s public.";
pub(crate) const UNVERIFIED: Error = "The snapshot couldn’t be verified as public plain text. Revoke it in Shared links in case it’s public.";
pub(crate) const UNREVOKED: Error =
    "The text host didn’t delete the snapshot. It may still be public.";
pub(crate) const STILL_PUBLIC: Error =
    "The text host still serves this snapshot publicly. Try revoking again.";
pub(crate) const UNCONFIRMED: Error =
    "The text host didn’t confirm the snapshot is gone. Try revoking again.";

struct Address {
    url: String,
    loopback: bool,
}

fn canonical(raw: &str) -> Result<Address, Error> {
    if raw.is_empty() {
        return Err(ADDRESS);
    }
    if raw.len() > MAX_ADDRESS {
        return Err(LONG);
    }
    if !raw.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err(ADDRESS);
    }
    if raw.contains(['@', '?', '#']) {
        return Err(EXTRAS);
    }
    if raw.contains(['\\', '%']) {
        return Err(PATH);
    }
    let (scheme, rest) = raw.split_once("://").ok_or(ADDRESS)?;
    let secure = if scheme.eq_ignore_ascii_case("https") {
        true
    } else if scheme.eq_ignore_ascii_case("http") {
        false
    } else {
        return Err(SCHEME);
    };
    let (authority, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    let (host, port) = split_authority(authority)?;
    let host = host.to_ascii_lowercase();
    let loopback = host == "127.0.0.1" || host == "[::1]";
    if !secure && !loopback {
        return Err(SCHEME);
    }
    if !(loopback || dns_name(&host) || ipv4(&host) || ipv6(&host)) {
        return Err(ADDRESS);
    }
    let port = match port {
        None => String::new(),
        Some(text) => {
            let number = port_number(text)?;
            if number == if secure { 443 } else { 80 } {
                String::new()
            } else {
                format!(":{number}")
            }
        }
    };
    let path = folder(path)?;
    let url = format!(
        "{}://{host}{port}{path}",
        if secure { "https" } else { "http" }
    );
    if url.len() > MAX_ADDRESS {
        return Err(LONG);
    }
    let parsed = url::Url::parse(&url).map_err(|_| ADDRESS)?;
    if parsed.as_str() != url
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(ADDRESS);
    }
    Ok(Address { url, loopback })
}

fn split_authority(authority: &str) -> Result<(&str, Option<&str>), Error> {
    if authority.is_empty() {
        return Err(ADDRESS);
    }
    if authority.starts_with('[') {
        let end = authority.find(']').ok_or(ADDRESS)?;
        let (host, after) = authority.split_at(end + 1);
        return match after {
            "" => Ok((host, None)),
            _ => after
                .strip_prefix(':')
                .map(|p| (host, Some(p)))
                .ok_or(ADDRESS),
        };
    }
    match authority.split_once(':') {
        None => Ok((authority, None)),
        Some((host, port)) => Ok((host, Some(port))),
    }
}

fn port_number(text: &str) -> Result<u16, Error> {
    if text.is_empty()
        || text.len() > 5
        || text.starts_with('0')
        || !text.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(ADDRESS);
    }
    text.parse::<u16>().ok().filter(|n| *n != 0).ok_or(ADDRESS)
}

fn dns_name(host: &str) -> bool {
    if host.len() > 253 {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        && !labels
            .last()
            .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()))
}

fn ipv4(host: &str) -> bool {
    host.parse::<std::net::Ipv4Addr>()
        .is_ok_and(|ip| ip.to_string() == host)
}

fn ipv6(host: &str) -> bool {
    host.strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .and_then(|h| {
            h.parse::<std::net::Ipv6Addr>()
                .ok()
                .filter(|ip| ip.to_string() == h)
        })
        .is_some()
}

fn folder(path: &str) -> Result<String, Error> {
    if path.is_empty() || path == "/" {
        return Ok("/".into());
    }
    let inner = path.strip_prefix('/').ok_or(PATH)?;
    let inner = inner.strip_suffix('/').unwrap_or(inner);
    for segment in inner.split('/') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || !segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
        {
            return Err(PATH);
        }
    }
    Ok(format!("/{inner}/"))
}

pub(crate) fn base(raw: &str) -> Result<String, Error> {
    canonical(raw).map(|a| a.url)
}

fn exact(raw: &str) -> Result<Address, Error> {
    let address = canonical(raw)?;
    if address.url != raw {
        return Err(CANONICAL);
    }
    Ok(address)
}

fn snapshot_id(id: &str) -> Result<(), Error> {
    if id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(())
    } else {
        Err(BAD_ID)
    }
}

pub(crate) fn link(base: &str, id: &str) -> Result<String, Error> {
    let address = exact(base)?;
    snapshot_id(id)?;
    Ok(format!("{}{id}.txt", address.url))
}

fn bearer(token: &str) -> Result<Zeroizing<String>, Error> {
    let body = token.trim_end_matches('=');
    if token.len() < MIN_TOKEN
        || token.len() > MAX_TOKEN
        || body.is_empty()
        || !body.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'+' | b'/')
        })
    {
        return Err(TOKEN);
    }
    let mut header = Zeroizing::new(String::with_capacity(7 + token.len()));
    header.push_str("Bearer ");
    header.push_str(token);
    Ok(header)
}

fn credential_like(text: &str, token: &str) -> bool {
    if text.contains(token) {
        return true;
    }
    if text.contains("-----BEGIN") && text.contains("PRIVATE KEY-----") {
        return true;
    }
    const PREFIXES: [(&str, usize); 9] = [
        ("sk-ant-", 20),
        ("ghp_", 36),
        ("gho_", 36),
        ("ghs_", 36),
        ("github_pat_", 22),
        ("glpat-", 20),
        ("xoxb-", 20),
        ("xoxp-", 20),
        ("Bearer ", 20),
    ];
    let secret_byte =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'+' | b'/');
    for (prefix, min) in PREFIXES {
        for (at, _) in text.match_indices(prefix) {
            let tail = &text.as_bytes()[at + prefix.len()..];
            if tail.iter().take_while(|b| secret_byte(**b)).count() >= min {
                return true;
            }
        }
    }
    for (at, _) in text.match_indices("AKIA") {
        let tail = &text.as_bytes()[at + 4..];
        if tail.len() >= 16
            && tail[..16]
                .iter()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

struct Target {
    write: String,
    public: String,
    loopback: bool,
}

fn target(write: &str, public: &str, id: &str) -> Result<Target, Error> {
    let w = exact(write)?;
    let p = exact(public)?;
    if w.loopback != p.loopback {
        return Err(MIXED);
    }
    snapshot_id(id)?;
    Ok(Target {
        write: format!("{}{id}.txt", w.url),
        public: format!("{}{id}.txt", p.url),
        loopback: w.loopback,
    })
}

fn client(loopback: bool) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(!loopback)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .save_redirect_history(false)
        .max_idle_connections(0)
        .max_idle_connections_per_host(0)
        .accept_encoding("identity")
        .timeout_global(Some(Duration::from_secs(60)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(20)));
    let config = if loopback { config.proxy(None) } else { config };
    config.build().into()
}

fn identity(res: &ureq::http::Response<ureq::Body>) -> bool {
    let mut codings = res.headers().get_all("content-encoding").iter();
    codings.all(|v| {
        v.to_str()
            .is_ok_and(|s| s.trim().eq_ignore_ascii_case("identity"))
    })
}

fn plain_text(res: &ureq::http::Response<ureq::Body>, ascii: bool) -> bool {
    let mut types = res.headers().get_all("content-type").iter();
    let (Some(value), None) = (types.next(), types.next()) else {
        return false;
    };
    let Ok(value) = value.to_str() else {
        return false;
    };
    let mut parts = value.split(';');
    if !parts
        .next()
        .is_some_and(|m| m.trim().eq_ignore_ascii_case("text/plain"))
    {
        return false;
    }
    let mut charset = None;
    for param in parts {
        let Some((key, val)) = param.split_once('=') else {
            return false;
        };
        if key.trim().eq_ignore_ascii_case("charset") {
            if charset.is_some() {
                return false;
            }
            let val = val.trim();
            let val = val
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(val);
            charset = Some(val.eq_ignore_ascii_case("utf-8") || val.eq_ignore_ascii_case("utf8"));
        }
    }
    charset.unwrap_or(ascii)
}

fn read_capped(res: &mut ureq::http::Response<ureq::Body>) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    res.body_mut()
        .as_reader()
        .take(MAX_TEXT as u64 + 1)
        .read_to_end(&mut body)
        .ok()?;
    (body.len() <= MAX_TEXT).then_some(body)
}

fn served_exactly(agent: &ureq::Agent, public: &str, bytes: &[u8]) -> bool {
    let Ok(mut res) = agent
        .get(public)
        .header("Accept", "text/plain")
        .header("Cache-Control", "no-cache")
        .call()
    else {
        return false;
    };
    if res.status().as_u16() != 200 || !identity(&res) || !plain_text(&res, bytes.is_ascii()) {
        return false;
    }
    if let Some(length) = res.headers().get("content-length") {
        if res.headers().get_all("content-length").iter().count() != 1 {
            return false;
        }
        if length
            .to_str()
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
            != Some(bytes.len())
        {
            return false;
        }
    }
    read_capped(&mut res).is_some_and(|body| body == bytes)
}

fn never_sent(error: &ureq::Error) -> bool {
    use std::io::ErrorKind::*;
    match error {
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => true,
        ureq::Error::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect) => true,
        ureq::Error::Io(io) => matches!(
            io.kind(),
            ConnectionRefused | AddrNotAvailable | NetworkUnreachable | HostUnreachable
        ),
        _ => false,
    }
}

pub(super) fn check(
    write: &str,
    public: &str,
    id: &str,
    token: &str,
    text: Option<&str>,
) -> Result<(), Error> {
    target(write, public, id)?;
    bearer(token)?;
    if write.contains(token)
        || public.contains(token)
        || text.is_some_and(|s| credential_like(s, token))
    {
        return Err(SECRET);
    }
    Ok(())
}

pub(crate) fn publish(
    write: &str,
    public: &str,
    id: &str,
    token: &str,
    bytes: &[u8],
) -> Result<(), Error> {
    let target = target(write, public, id)?;
    let auth = bearer(token)?;
    if bytes.is_empty() {
        return Err(EMPTY);
    }
    if bytes.len() > MAX_TEXT {
        return Err(LARGE);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| UTF8)?;
    if text.trim().is_empty() {
        return Err(EMPTY);
    }
    if write.contains(token) || public.contains(token) || credential_like(text, token) {
        return Err(SECRET);
    }
    let agent = client(target.loopback);
    let res = agent
        .put(&target.write)
        .header("Authorization", auth.as_str())
        .header("If-None-Match", "*")
        .header("Cache-Control", "no-store")
        .header("Content-Type", "text/plain; charset=utf-8")
        .send(bytes);
    drop(auth);
    let res = match res {
        Ok(res) => res,
        Err(error) if never_sent(&error) => return Err(NETWORK),
        Err(_) => return Err(UNSURE),
    };
    match res.status().as_u16() {
        200 | 201 | 204 => {}
        300..=399 => return Err(REDIRECT),
        401 | 403 => return Err(DENIED),
        409 | 412 => return Err(EXISTS),
        400 | 404 | 405 | 411 | 413 | 414 | 415 | 422 | 429 => return Err(REFUSED),
        _ => return Err(UNSURE),
    }
    drop(res);
    if served_exactly(&agent, &target.public, bytes) {
        Ok(())
    } else {
        Err(UNVERIFIED)
    }
}

pub(crate) fn revoke(write: &str, public: &str, id: &str, token: &str) -> Result<(), Error> {
    let target = target(write, public, id)?;
    let auth = bearer(token)?;
    if write.contains(token) || public.contains(token) {
        return Err(SECRET);
    }
    let agent = client(target.loopback);
    let res = agent
        .delete(&target.write)
        .header("Authorization", auth.as_str())
        .call();
    drop(auth);
    let res = res.map_err(|_| UNREVOKED)?;
    match res.status().as_u16() {
        200 | 202 | 204 | 404 | 410 => {}
        300..=399 => return Err(REDIRECT),
        401 | 403 => return Err(DENIED),
        _ => return Err(UNREVOKED),
    }
    drop(res);
    let res = agent
        .get(&target.public)
        .header("Accept", "text/plain")
        .header("Cache-Control", "no-cache")
        .call()
        .map_err(|_| UNCONFIRMED)?;
    match res.status().as_u16() {
        404 | 410 => Ok(()),
        200..=299 => Err(STILL_PUBLIC),
        _ => Err(UNCONFIRMED),
    }
}

#[cfg(test)]
mod tests;
