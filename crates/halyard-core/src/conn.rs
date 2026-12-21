//! One live connection to a server, on a thread of its own: it opens the tunnel and the socket,
//! speaks the server's RPC protocol, and comes back by itself when the line drops.
//!
//! Requests are never replayed after a drop: each one that was waiting fails, and whoever sent it
//! decides. Streams end too, and start again when the owner hears [`Event::Online`].

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};

use crate::api::{self, Error};
use crate::config::Server;
use crate::json::Json;
use crate::tunnel;

/// Quiet for this long, and the client asks whether the server is still there.
const PING_AFTER: Duration = Duration::from_secs(10);
/// Quiet for this long, and the connection counts as lost.
const LOST_AFTER: Duration = Duration::from_secs(25);

enum Cmd {
    Send { id: u64, tag: String, payload: Value, stream: bool },
    Cancel(u64),
    Retry,
}

#[derive(Debug)]
pub enum Event {
    Connecting,
    /// Connected. `base` is where HTTP requests go while this connection lasts.
    Online { base: String },
    /// Lost. Tries again in `retry_ms`.
    Offline { why: String, retry_ms: u64 },
    /// Needs the user: another sign-in, or another version.
    Blocked(String),
    Reply { id: u64, result: Result<Value, String> },
    Item { id: u64, value: Value },
}

pub struct Conn {
    cmds: UnboundedSender<Cmd>,
    pub events: Receiver<Event>,
    next: u64,
}

struct Out {
    events: Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Out {
    fn send(&self, e: Event) {
        let _ = self.events.send(e);
        (self.wake)();
    }
}

impl Conn {
    /// Starts connecting. `wake` is called, from another thread, whenever an event is ready.
    /// Dropping the `Conn` closes the connection.
    pub fn start(server: Server, wake: Arc<dyn Fn() + Send + Sync>) -> Conn {
        let (cmds, inbox) = unbounded_channel();
        let (events, rx) = channel();
        std::thread::Builder::new()
            .name("halyard-conn".into())
            .spawn(move || {
                #[allow(deprecated)]
                let _ = rustls::crypto::ring::default_provider().install_default();
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a tokio runtime starts");
                rt.block_on(run(server, inbox, Out { events, wake }));
                // A blocked DNS lookup or connect must not hold up closing the app.
                rt.shutdown_background();
            })
            .expect("a thread starts");
        Conn { cmds, events: rx, next: 0 }
    }

    fn begin(&mut self, tag: &str, payload: Value, stream: bool) -> u64 {
        self.next += 1;
        let _ = self.cmds.send(Cmd::Send { id: self.next, tag: tag.into(), payload, stream });
        self.next
    }

    /// Sends a request. Its id comes back in one [`Event::Reply`].
    pub fn call(&mut self, tag: &str, payload: Value) -> u64 {
        self.begin(tag, payload, false)
    }

    /// Starts a stream: any number of [`Event::Item`], then an [`Event::Reply`] when it ends.
    pub fn stream(&mut self, tag: &str, payload: Value) -> u64 {
        self.begin(tag, payload, true)
    }

    pub fn cancel(&self, id: u64) {
        let _ = self.cmds.send(Cmd::Cancel(id));
    }

    /// Tries now, rather than when the wait is over.
    pub fn retry(&self) {
        let _ = self.cmds.send(Cmd::Retry);
    }
}

/// What a failed request says, from the causes the server's RPC layer sends.
pub fn failure(exit: &Value) -> String {
    for cause in exit.list("cause") {
        match cause.s("_tag") {
            "Fail" => {
                let e = &cause["error"];
                let (said, detail) = (e.s("message"), e.s("detail"));
                return match (said.is_empty(), detail.is_empty()) {
                    (false, false) if !said.contains(detail) => format!("{said} {detail}"),
                    (false, _) => said.into(),
                    (true, false) => detail.into(),
                    // Only the kind of error is left to go by.
                    (true, true) if !e.s("_tag").is_empty() => format!("The request failed ({}).", e.s("_tag")),
                    _ => "The request failed.".into(),
                };
            }
            "Die" => {
                let d = &cause["defect"];
                let said = d.as_str().unwrap_or(d.s("message"));
                return if said.is_empty() { "The server hit an error.".into() } else { said.into() };
            }
            _ => {}
        }
    }
    "The request was interrupted.".into()
}

/// Opens the way to the server and returns where it answers and the socket's address.
fn reach(server: &Server) -> Result<(Option<tunnel::Tunnel>, String, String), Error> {
    let tunnel = if server.ssh.is_empty() { None } else { Some(tunnel::open(&server.ssh, &server.base)?) };
    let base = tunnel.as_ref().map_or(server.base.clone(), |t| t.base.clone());
    let about = api::about(&base)?;
    if let Some(why) = api::mismatch(&about) {
        return Err(Error::Auth(why));
    }
    // A different machine at the saved address must not be handed this one's sign-in.
    if about.id != server.id {
        return Err(Error::Auth(format!("{} is now a different T3 Code server. Pair with it again.", server.base)));
    }
    let socket = api::socket_url(&base, &server.token).map_err(|e| match e {
        Error::Auth(_) => Error::Auth(format!("{} no longer accepts the saved sign-in. Pair with it again.", server.name)),
        e => e,
    })?;
    Ok((tunnel, base, socket))
}

/// Waits, failing what arrives meanwhile. False when the app is done with this connection.
async fn pause(inbox: &mut UnboundedReceiver<Cmd>, out: &Out, wait: Option<Duration>) -> bool {
    let until = tokio::time::Instant::now() + wait.unwrap_or(Duration::from_secs(1 << 30));
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(until) => return true,
            cmd = inbox.recv() => match cmd {
                None => return false,
                Some(Cmd::Retry) => return true,
                Some(Cmd::Send { id, .. }) => out.send(Event::Reply { id, result: Err("Not connected.".into()) }),
                Some(Cmd::Cancel(_)) => {}
            },
        }
    }
}

async fn run(server: Server, mut inbox: UnboundedReceiver<Cmd>, out: Out) {
    let mut attempt = 0u32;
    loop {
        out.send(Event::Connecting);
        let s = server.clone();
        let mut reached = tokio::task::spawn_blocking(move || reach(&s));
        let reached = loop {
            tokio::select! {
                r = &mut reached => break r.unwrap_or_else(|_| Err(Error::Other("Connecting failed.".into()))),
                cmd = inbox.recv() => match cmd {
                    None => return,
                    Some(Cmd::Send { id, .. }) => out.send(Event::Reply { id, result: Err("Not connected.".into()) }),
                    Some(_) => {}
                },
            }
        };
        let why = match reached {
            Err(Error::Auth(why)) => {
                out.send(Event::Blocked(why));
                if !pause(&mut inbox, &out, None).await {
                    return;
                }
                attempt = 0;
                continue;
            }
            Err(Error::Other(why)) => why,
            Ok((_tunnel, base, socket)) => {
                let started = Instant::now();
                match talk(&socket, base, &mut inbox, &out).await {
                    None => return,
                    Some(why) => {
                        // Only a connection that lasted starts the waits over.
                        if started.elapsed() > Duration::from_secs(20) {
                            attempt = 0;
                        }
                        why
                    }
                }
            }
        };
        let mut jitter = [0u8; 1];
        let _ = getrandom::fill(&mut jitter);
        let wait = (1000u64 << attempt.min(5)).min(30_000) * (80 + u64::from(jitter[0]) * 40 / 255) / 100;
        attempt += 1;
        out.send(Event::Offline { why, retry_ms: wait });
        if !pause(&mut inbox, &out, Some(Duration::from_millis(wait))).await {
            return;
        }
    }
}

/// Runs one socket until it is lost, and says why. None when the app is done with it.
async fn talk(socket: &str, base: String, inbox: &mut UnboundedReceiver<Cmd>, out: &Out) -> Option<String> {
    let config = WebSocketConfig::default().max_message_size(Some(512 << 20)).max_frame_size(Some(512 << 20));
    let opened = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async_with_config(socket, Some(config), true)).await;
    let ws = match opened {
        Err(_) => return Some("The server did not answer in time.".into()),
        // The error can quote the address, whose ticket is a credential.
        Ok(Err(_)) => return Some("The server refused the connection.".into()),
        Ok(Ok((ws, _))) => ws,
    };
    let (mut sink, mut source) = ws.split();
    out.send(Event::Online { base });
    // Whether each request still waiting is a stream.
    let mut waiting: HashMap<u64, bool> = HashMap::new();
    let mut heard = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    let lost = loop {
        let mut replies: Vec<Value> = Vec::new();
        tokio::select! {
            cmd = inbox.recv() => match cmd {
                None => {
                    let _ = sink.close().await;
                    return None;
                }
                Some(Cmd::Send { id, tag, payload, stream }) => {
                    waiting.insert(id, stream);
                    replies.push(json!({"_tag": "Request", "id": id.to_string(), "tag": tag, "payload": payload, "headers": []}));
                }
                Some(Cmd::Cancel(id)) => if waiting.remove(&id).is_some() {
                    replies.push(json!({"_tag": "Interrupt", "requestId": id.to_string()}));
                },
                Some(Cmd::Retry) => {}
            },
            _ = tick.tick() => {
                if heard.elapsed() > LOST_AFTER {
                    break "The server stopped answering.".to_owned();
                }
                if heard.elapsed() > PING_AFTER {
                    replies.push(json!({"_tag": "Ping"}));
                }
            },
            got = source.next() => {
                heard = Instant::now();
                let text = match got {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Binary(b))) => match String::from_utf8(b.into()) { Ok(s) => s.into(), Err(_) => continue },
                    Some(Ok(Message::Close(_))) | None => break "The server closed the connection.".to_owned(),
                    Some(Ok(_)) => continue,
                    Some(Err(e)) => break format!("The connection was lost: {e}"),
                };
                let Ok(value) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                let batch = match value { Value::Array(a) => a, v => vec![v] };
                let mut broken = false;
                for mut m in batch {
                    let id = m.s("requestId").parse::<u64>().unwrap_or(0);
                    match m.s("_tag") {
                        "Chunk" => {
                            if waiting.get(&id) == Some(&true) && let Some(Value::Array(values)) = m.get_mut("values").map(Value::take) {
                                for value in values {
                                    let _ = out.events.send(Event::Item { id, value });
                                }
                            }
                            replies.push(json!({"_tag": "Ack", "requestId": id.to_string()}));
                        }
                        "Exit" => if waiting.remove(&id).is_some() {
                            let exit = &mut m["exit"];
                            let result = if exit.s("_tag") == "Success" { Ok(exit.get_mut("value").map(Value::take).unwrap_or(Value::Null)) } else { Err(failure(exit)) };
                            let _ = out.events.send(Event::Reply { id, result });
                        },
                        "Ping" => replies.push(json!({"_tag": "Pong"})),
                        "Defect" | "ClientProtocolError" => broken = true,
                        _ => {}
                    }
                }
                (out.wake)();
                if broken {
                    break "The server did not understand this version of Halyard.".to_owned();
                }
            }
        }
        for r in replies {
            if let Err(e) = sink.feed(Message::text(r.to_string())).await {
                return Some(end(waiting, out, format!("The connection was lost: {e}")));
            }
        }
        if let Err(e) = sink.flush().await {
            break format!("The connection was lost: {e}");
        }
    };
    Some(end(waiting, out, lost))
}

fn end(waiting: HashMap<u64, bool>, out: &Out, why: String) -> String {
    for (id, stream) in waiting {
        if !stream {
            out.send(Event::Reply { id, result: Err(why.clone()) });
        }
    }
    why
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_says_what_the_server_said() {
        assert_eq!(failure(&json!({"_tag": "Failure", "cause": [{"_tag": "Fail", "error": {"_tag": "X", "message": "No.", "detail": "Busy"}}]})), "No. Busy");
        assert_eq!(failure(&json!({"cause": [{"_tag": "Die", "defect": "boom"}]})), "boom");
        assert_eq!(failure(&json!({"cause": [{"_tag": "Interrupt"}]})), "The request was interrupted.");
    }
}
