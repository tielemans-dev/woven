use super::{Error, Header, Server, Stop, Transport, clean, schema};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read},
    time::Duration,
};
use zeroize::Zeroizing;
const VERSION: &str = "2025-11-25";
const LIMIT: u64 = 1024 * 1024;
pub(in crate::agents) const DENIED: Error =
    "Access denied or expired. Reconnect with a new credential.";
const INVALID: Error = "This server returned an invalid or unsupported MCP response.";
const REJECTED: Error = "The connector refused this operation. No automatic retry.";
const NETWORK: Error = "The connector didn’t answer. Check the address and whether it is running.";
const LARGE: Error = "The reply is too large to review safely.";
const CHANGED: Error = "The tool changed. Refresh and review it again.";

pub(crate) trait Session {
    fn exchange(
        &mut self,
        version: Option<&str>,
        id: Option<u32>,
        body: Value,
    ) -> Result<Value, Error>;
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub schema: Value,
    digest: [u8; 32],
}
impl Tool {
    pub fn available(&self) -> bool {
        schema::allowed(&self.name)
    }
    pub fn validate(&self, text: &str) -> Result<Value, Error> {
        if text.len() > 4096 {
            return Err("Use up to 4 KB of JSON.");
        }
        let args =
            serde_json::from_str(text).map_err(|_| "Enter the arguments as a JSON object.")?;
        schema::validate(&self.name, &self.schema, &args)?;
        Ok(args)
    }
}

pub enum Response {
    Tools(Vec<Tool>),
    Text(String),
}
#[derive(Clone)]
pub enum Action {
    Discover,
    Call(Tool, Value),
}

fn digest(value: &Value) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(value.to_string().as_bytes()).into()
}

pub(super) fn decode(data: &str, id: u32) -> Result<Option<Value>, Error> {
    let mut packet: Value = serde_json::from_str(data).map_err(|_| INVALID)?;
    if packet["jsonrpc"] != "2.0" {
        return Err(INVALID);
    }
    if packet.get("method").is_some() {
        if packet.get("id").is_none() {
            return Ok(None);
        }
        return Err("This connector needs a client capability that hasn’t been granted.");
    }
    if packet["id"] != id {
        return Err(INVALID);
    }
    if packet.get("error").is_some() {
        return Err(REJECTED);
    }
    if !packet["result"].is_object() {
        return Err(INVALID);
    }
    Ok(Some(packet["result"].take()))
}

fn response(body: impl Read, id: u32, sse: bool) -> Result<Value, Error> {
    let mut reader = BufReader::new(body.take(LIMIT + 1));
    let mut data = String::new();
    if !sse {
        reader.read_to_string(&mut data).map_err(|_| INVALID)?;
        if data.len() > LIMIT as usize {
            return Err(LARGE);
        }
        return decode(&data, id)?.ok_or(INVALID);
    }
    let mut line = String::new();
    let mut size = 0;
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|_| INVALID)?;
        size += n;
        if size > LIMIT as usize {
            return Err(LARGE);
        }
        if n == 0 {
            return Err(INVALID);
        }
        let part = line.trim_end_matches(['\r', '\n']);
        if part.is_empty() && !data.is_empty() {
            if let Some(result) = decode(&data, id)? {
                return Ok(result);
            }
            data.clear();
        } else if let Some(chunk) = part.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(chunk.strip_prefix(' ').unwrap_or(chunk));
        }
    }
}

pub(crate) struct Remote<'a> {
    agent: ureq::Agent,
    server: &'a Server,
    auth: &'a Header,
    session: Option<Zeroizing<String>>,
    version: Option<String>,
}
impl<'a> Remote<'a> {
    pub(crate) fn new(server: &'a Server, auth: &'a Header) -> Self {
        Self {
            agent: client(),
            server,
            auth,
            session: None,
            version: None,
        }
    }
}
pub(crate) fn client() -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .timeout_connect(Some(Duration::from_secs(6)))
        .build()
        .into()
}
impl Session for Remote<'_> {
    fn exchange(
        &mut self,
        version: Option<&str>,
        id: Option<u32>,
        body: Value,
    ) -> Result<Value, Error> {
        let mut req = self
            .agent
            .post(&self.server.address)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json");
        if let Some(version) = version {
            self.version = Some(version.to_owned());
            req = req.header("MCP-Protocol-Version", version);
        }
        if let Some(session) = &self.session {
            req = req.header("Mcp-Session-Id", session.as_str());
        }
        if let Some(header) = self.auth.as_ref() {
            req = req.header(header.0.as_str(), header.1.as_str());
        }
        let mut res = req.send(body.to_string()).map_err(|_| NETWORK)?;
        match res.status().as_u16() {
            401 | 403 => {
                self.session = None;
                return Err(DENIED);
            }
            404 if version.is_some() => {
                self.session = None;
                return Err("The server ended this session. Reconnect and check before retrying.");
            }
            300..=399 => return Err("Redirects are blocked. Verify the final connector address."),
            200 | 202 | 204 => {}
            _ => return Err(REJECTED),
        }
        if version.is_none()
            && let Some(s) = res.headers().get("Mcp-Session-Id")
        {
            let s = s.to_str().map_err(|_| INVALID)?;
            if s.is_empty() || s.len() > 512 || !s.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(INVALID);
            }
            self.session = Some(Zeroizing::new(s.to_owned()));
        }
        let Some(id) = id else {
            return Ok(Value::Null);
        };
        let mime = res
            .headers()
            .get("Content-Type")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
            .unwrap_or_default()
            .trim();
        let sse = mime.eq_ignore_ascii_case("text/event-stream");
        if !sse && !mime.eq_ignore_ascii_case("application/json") {
            return Err(INVALID);
        }
        response(res.body_mut().as_reader(), id, sse)
    }
}
impl Drop for Remote<'_> {
    fn drop(&mut self) {
        if let Some(session) = &self.session {
            let mut end = self
                .agent
                .delete(&self.server.address)
                .header("Mcp-Session-Id", session.as_str())
                .header(
                    "MCP-Protocol-Version",
                    self.version.as_deref().unwrap_or(VERSION),
                );
            if let Some(header) = self.auth.as_ref() {
                end = end.header(header.0.as_str(), header.1.as_str());
            }
            let _ = end
                .config()
                .timeout_global(Some(Duration::from_secs(3)))
                .build()
                .call();
        }
    }
}

fn display(text: &str) -> String {
    text.chars()
        .filter(|c| matches!(c, '\n' | '\t') || super::safe(*c))
        .collect()
}

fn list(session: &mut dyn Session, version: &str, stop: &Stop) -> Result<Vec<Tool>, Error> {
    let mut tools: Vec<Tool> = Vec::new();
    let mut params = json!({});
    let mut bytes = 0;
    for id in 2..10 {
        stop.check()?;
        let reply = session.exchange(
            Some(version),
            Some(id),
            json!({"jsonrpc":"2.0","id":id,"method":"tools/list","params":params}),
        )?;
        let Some(batch) = reply["tools"].as_array() else {
            return Err(INVALID);
        };
        for item in batch {
            bytes += item.to_string().len();
            if tools.len() >= 256 || bytes > LIMIT as usize {
                return Err(LARGE);
            }
            let name = item["name"].as_str().ok_or(INVALID)?;
            if !clean(name)
                || name.is_empty()
                || name.len() > 128
                || tools.iter().any(|t| t.name == name)
            {
                return Err(INVALID);
            }
            let schema = &item["inputSchema"];
            if !schema.is_object() {
                return Err(INVALID);
            }
            let description = display(item["description"].as_str().unwrap_or_default())
                .chars()
                .take(400)
                .collect();
            tools.push(Tool {
                name: name.into(),
                description,
                schema: schema.clone(),
                digest: digest(item),
            });
        }
        if reply["nextCursor"].is_null() {
            return Ok(tools);
        }
        let cursor = reply["nextCursor"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 1024)
            .ok_or(INVALID)?;
        params = json!({"cursor":cursor});
    }
    Err(LARGE)
}

fn interact(session: &mut dyn Session, action: Action, stop: &Stop) -> Result<Response, Error> {
    stop.check()?;
    let init=session.exchange(None,Some(1),json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":VERSION,"capabilities":{},"clientInfo":{"name":crate::product::PRODUCT,"version":env!("CARGO_PKG_VERSION")}}}))?;
    let version = init["protocolVersion"].as_str().ok_or(INVALID)?;
    if !matches!(
        version,
        VERSION | "2025-06-18" | "2025-03-26" | "2024-11-05"
    ) || !init["capabilities"]["tools"].is_object()
    {
        return Err("This MCP server didn’t offer compatible tools.");
    }
    stop.check()?;
    session.exchange(
        Some(version),
        None,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )?;
    let tools = list(session, version, stop)?;
    let Action::Call(tool, args) = action else {
        return Ok(Response::Tools(tools));
    };
    if !tools.contains(&tool) {
        return Err(CHANGED);
    }
    schema::validate(&tool.name, &tool.schema, &args)?;
    stop.check()?;
    let reply=session.exchange(Some(version),Some(10),json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":tool.name,"arguments":args}}))?;
    stop.check()?;
    if reply.get("isError").is_some_and(|v| v != false) {
        return Err(REJECTED);
    }
    let mut text = String::new();
    if let Some(parts) = reply["content"].as_array() {
        for part in parts {
            if part["type"] != "text" {
                continue;
            }
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(part["text"].as_str().ok_or(INVALID)?);
        }
    }
    if text.is_empty()
        && let Some(data) = reply.get("structuredContent")
    {
        text = data.to_string();
    }
    if text.len() > 32 * 1024 {
        return Err(LARGE);
    }
    let text = display(&text);
    if text.trim().is_empty() {
        return Err("No text was returned. Files and links stayed closed.");
    }
    Ok(Response::Text(text))
}

pub(super) fn run(
    server: &Server,
    auth: Header,
    action: Action,
    stop: Stop,
) -> Result<Response, Error> {
    stop.check()?;
    let response = match server.transport {
        Transport::Http => interact(&mut Remote::new(server, &auth), action, &stop),
        Transport::Command => {
            #[cfg(target_os = "macos")]
            {
                interact(
                    &mut super::command::Child::launch(server, &stop)?,
                    action,
                    &stop,
                )
            }
            #[cfg(not(target_os = "macos"))]
            {
                Err("Local connectors require a supported sandbox.")
            }
        }
    }?;
    stop.check()?;
    if let Some((_, key)) = auth {
        let token = key.strip_prefix("Bearer ").unwrap_or(&key);
        let leaks = match &response {
            Response::Text(text) => text.contains(token),
            Response::Tools(tools) => tools.iter().any(|t| {
                t.name.contains(token)
                    || t.description.contains(token)
                    || t.schema.to_string().contains(token)
            }),
        };
        if leaks {
            return Err("The reply was discarded because it included the server’s credential.");
        }
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_expired_named_header_is_never_retried_or_reused_to_end_the_session() {
        use super::super::Auth;
        use std::{io::Write, net::TcpListener};
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Server::new(
            "Sample",
            Transport::Http,
            &format!("http://{}/mcp", socket.local_addr().unwrap()),
            Auth::Custom("X-Studio-Token".into()),
        )
        .unwrap();
        let auth = server
            .auth
            .header(Zeroizing::new("synthetic-value".into()))
            .unwrap();
        let peer = std::thread::spawn(move || {
            for initialized in [false, true] {
                let (mut client, _) = socket.accept().unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut req = BufReader::new(&client);
                let mut fields = Vec::new();
                loop {
                    let mut line = String::new();
                    assert!(req.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    fields.push(line.trim().to_ascii_lowercase());
                }
                assert!(fields[0].starts_with("post /mcp "));
                assert_eq!(
                    fields
                        .iter()
                        .filter(|v| v.as_str() == "x-studio-token: synthetic-value")
                        .count(),
                    1
                );
                assert!(
                    !fields
                        .iter()
                        .any(|v| v.starts_with("authorization:") || v.starts_with("cookie:"))
                );
                assert_eq!(
                    fields.iter().any(|v| v == "mcp-session-id: test"),
                    initialized
                );
                let n = fields
                    .iter()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                req.read_exact(&mut vec![0; n]).unwrap();
                let status = if initialized {
                    "401 Unauthorized"
                } else {
                    "200 OK\r\nMcp-Session-Id: test"
                };
                let body = if initialized {
                    String::new()
                } else {
                    json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":VERSION,"capabilities":{"tools":{}}}}).to_string()
                };
                write!(client,"HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            }
            socket
        });
        assert_eq!(
            run(&server, auth, Action::Discover, Stop::default()).err(),
            Some(DENIED)
        );
        let listener = peer.join().unwrap();
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    #[test]
    fn refuses_a_response_for_another_request() {
        assert_eq!(
            decode(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#, 10),
            Err(INVALID)
        );
        assert!(
            decode(
                r#"{"jsonrpc":"2.0","method":"elicitation/create","id":10}"#,
                10
            )
            .is_err()
        );
    }
    #[test]
    fn reads_one_event_and_ignores_notifications() {
        let s = ": hi\r\n\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\ndata: {\"jsonrpc\":\"2.0\",\ndata: \"id\":2,\"result\":{\"tools\":[]}}\n\ntrailing";
        assert_eq!(
            response(s.as_bytes(), 2, true).unwrap(),
            json!({"tools":[]})
        );
    }
}
