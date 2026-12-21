//! The HTTP side of a server: who it is, signing in, socket tickets, history and uploads.

use std::time::Duration;

use serde_json::Value;

use crate::config::Server;
use crate::json::Json;

pub const PROTOCOL: i64 = 2;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The saved sign-in no longer works.
    Auth(String),
    Other(String),
}

impl Error {
    pub fn text(&self) -> &str {
        match self {
            Error::Auth(s) | Error::Other(s) => s,
        }
    }
}

fn agent(secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(secs))).http_status_as_error(false).max_redirects(0).build().into()
}

fn finish(sent: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Vec<u8>, Error> {
    let mut res = sent.map_err(|e| match e {
        ureq::Error::Timeout(_) => Error::Other("The server did not answer in time.".into()),
        e => Error::Other(format!("Could not reach the server: {e}")),
    })?;
    let status = res.status().as_u16();
    let body = res.body_mut().with_config().limit(256 << 20).read_to_vec().map_err(|e| Error::Other(format!("The server's answer was cut short: {e}")))?;
    if (200..300).contains(&status) {
        return Ok(body);
    }
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let said = [v.s("message"), v.s("reason"), v.s("code")].into_iter().find(|s| !s.is_empty()).unwrap_or("The server refused");
    let text = format!("{said} (HTTP {status})");
    Err(if matches!(status, 401 | 403) { Error::Auth(text) } else { Error::Other(text) })
}

fn json(sent: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, Error> {
    serde_json::from_slice(&finish(sent)?).map_err(|_| Error::Other("The server's answer was not JSON.".into()))
}

/// What a server says about itself before any sign-in.
#[derive(Clone, Debug)]
pub struct About {
    pub id: String,
    pub name: String,
    pub version: String,
    pub protocol: i64,
}

pub fn about(base: &str) -> Result<About, Error> {
    let v = json(agent(15).get(format!("{base}/.well-known/t3/environment")).call())?;
    if v.s("environmentId").is_empty() {
        return Err(Error::Other("That address answered, but it is not a T3 Code server.".into()));
    }
    let name = if v.s("label").is_empty() { base } else { v.s("label") };
    Ok(About { id: v.s("environmentId").into(), name: name.into(), version: v.s("serverVersion").into(), protocol: v.n("orchestrationProtocolVersion").max(1.0) as i64 })
}

/// Why this client can't use a server, if it can't.
pub fn mismatch(a: &About) -> Option<String> {
    match a.protocol.cmp(&PROTOCOL) {
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(format!("{} runs T3 Code {}, which is newer than this Halyard understands. Update Halyard.", a.name, a.version)),
        std::cmp::Ordering::Less => Some(format!("{} runs T3 Code {}, which is too old for Halyard. Update T3 Code there.", a.name, a.version)),
    }
}

fn os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        _ => "Linux",
    }
}

/// Trades a one-time code for a saved sign-in. `ssh` is the machine the address is seen from.
pub fn pair(reach: &str, base: &str, code: &str, ssh: Option<&str>) -> Result<Server, Error> {
    let a = about(reach)?;
    if let Some(why) = mismatch(&a) {
        return Err(Error::Other(why));
    }
    let form = [
        ("grant_type", "urn:ietf:params:oauth:grant-type:token-exchange"),
        ("subject_token", code),
        ("subject_token_type", "urn:t3:params:oauth:token-type:environment-bootstrap"),
        ("requested_token_type", "urn:ietf:params:oauth:token-type:access_token"),
        ("client_label", "Halyard"),
        ("client_device_type", "desktop"),
        ("client_os", os()),
    ];
    let v = json(agent(15).post(format!("{reach}/oauth/token")).send_form(form)).map_err(|e| match e {
        Error::Auth(_) => Error::Auth("That pairing code was not accepted. Codes work once and expire quickly.".into()),
        e => e,
    })?;
    if v.s("access_token").is_empty() {
        return Err(Error::Other("The server did not return a sign-in.".into()));
    }
    Ok(Server { id: a.id, name: a.name, base: base.into(), token: v.s("access_token").into(), ssh: ssh.unwrap_or("").into() })
}

/// The address of a new RPC socket. A ticket stands in for the token, which must not be in it.
pub fn socket_url(base: &str, token: &str) -> Result<String, Error> {
    let v = json(agent(15).post(format!("{base}/api/auth/websocket-ticket")).header("authorization", format!("Bearer {token}")).send_empty())?;
    let ticket: String = url::form_urlencoded::byte_serialize(v.s("ticket").as_bytes()).collect();
    if ticket.is_empty() {
        return Err(Error::Other("The server did not return a socket ticket.".into()));
    }
    Ok(format!("{}/ws?orchestrationProtocol={PROTOCOL}&clientSurface=desktop&clientOs={}&wsTicket={ticket}", base.replacen("http", "ws", 1), os()))
}

/// The page of a thread's rows before `cursor`.
pub fn history(base: &str, token: &str, thread: &str, cursor: &str) -> Result<Value, Error> {
    let q: String = url::form_urlencoded::byte_serialize(cursor.as_bytes()).collect();
    json(agent(30)
        .get(format!("{base}/api/orchestration/threads/{thread}/history?cursor={q}"))
        .header("authorization", format!("Bearer {token}"))
        .header("x-t3-orchestration-protocol", PROTOCOL.to_string())
        .call())
}

/// Sends an attachment's bytes to the signed address the server gave for it.
pub fn upload(base: &str, relative: &str, mime: &str, bytes: &[u8]) -> Result<(), Error> {
    finish(agent(300).post(format!("{base}{relative}")).header("content-type", mime).send(bytes)).map(drop)
}

/// Fetches a signed asset of the server, such as an image in a thread.
pub fn asset(base: &str, relative: &str) -> Result<Vec<u8>, Error> {
    finish(agent(60).get(format!("{base}{relative}")).call())
}
