//! Reaching a server through the user's own `ssh`, with its config, keys and agent.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::api::{self, Error};
use crate::config::Server;
use crate::link::{self, Target};

fn ssh() -> Command {
    let mut c = Command::new("ssh");
    // Never the shared connection other sessions hang on: it would end with this app.
    c.args(["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=15", "-o", "ControlMaster=no"]);
    // No console window flashing up on Windows.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    c
}

/// A local port that leads to a server. Closes with it, and with this process however that ends:
/// ssh runs `cat` on the far side, which stops once the pipe held here is gone.
pub struct Tunnel {
    pub base: String,
    child: Child,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn last_line(mut from: impl Read) -> String {
    let mut s = String::new();
    let _ = from.read_to_string(&mut s);
    s.trim().lines().last().unwrap_or("no reason given").to_owned()
}

pub fn open(host: &str, base: &str) -> Result<Tunnel, Error> {
    let fail = |s: String| Error::Other(s);
    if !link::is_ssh_host(host) {
        return Err(fail(format!("“{host}” is not an SSH host.")));
    }
    let url = url::Url::parse(base).map_err(|_| fail("The saved address is not valid.".into()))?;
    let far = format!("{}:{}", url.host_str().unwrap_or("127.0.0.1"), url.port_or_known_default().unwrap_or(80));
    let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| fail(e.to_string()))?.port();
    let mut child = ssh()
        .args(["-o", "ExitOnForwardFailure=yes", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3", "-L"])
        .args([&format!("127.0.0.1:{port}:{far}"), host, "cat"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| fail(format!("Could not run ssh: {e}")))?;
    let until = Instant::now() + Duration::from_secs(25);
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            return Err(fail(format!("ssh {host}: {}", child.stderr.take().map_or(String::new(), last_line))));
        }
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            // Drain what ssh says, or a full pipe would stop it.
            if let Some(mut err) = child.stderr.take() {
                std::thread::spawn(move || std::io::copy(&mut err, &mut std::io::sink()));
            }
            return Ok(Tunnel { base: format!("{}://127.0.0.1:{port}", url.scheme()), child });
        }
        if Instant::now() > until {
            let _ = child.kill();
            return Err(fail(format!("ssh {host} did not connect in time.")));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Asks the server running on a machine for a pairing link, with the `t3` that runs it when that
/// can be found: another version may not know its database.
pub const ASK: &str = r#"
home="${T3CODE_HOME:-$HOME/.t3}"
state="$home/userdata/server-runtime.json"
[ -f "$state" ] || { echo HALYARD-NO-SERVER; exit 0; }
v=$(sed -n 's/.*"serverVersion"[: ]*"\([^"]*\)".*/\1/p' "$state" | head -n 1)
bin="$home/runtime/versions/$v/t3"
if [ ! -x "$bin" ]; then
  PATH="$PATH:$HOME/.bun/bin:$HOME/.local/bin:$HOME/.npm-global/bin:/usr/local/bin:/opt/homebrew/bin"
  bin=$(command -v t3) || { echo HALYARD-NO-COMMAND; exit 0; }
fi
"$bin" pair --base-dir "$home" --label Halyard 2>&1
"#;

/// The pairing link in what `t3 pair` printed: the one for its own machine, when it gives one.
pub fn find_link(output: &str) -> Option<(String, String)> {
    let mut found = None;
    for word in output.split_whitespace() {
        let Some(at) = word.find("http") else { continue };
        if let Ok(Target::Pairing { base, code }) = link::parse(&word[at..]) {
            let local = base.contains("//127.0.0.1") || base.contains("//localhost");
            if local || found.is_none() {
                found = Some((base, code));
            }
            if local {
                break;
            }
        }
    }
    found
}

pub fn pair(host: &str) -> Result<Server, Error> {
    let fail = |s: String| Err(Error::Other(s));
    if !link::is_ssh_host(host) {
        return fail(format!("“{host}” is not an SSH host."));
    }
    let mut child = ssh()
        .args([host, "sh", "-s"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Other(format!("Could not run ssh: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(ASK.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| Error::Other(e.to_string()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    if text.contains("HALYARD-NO-SERVER") {
        return fail(format!("T3 Code is not running on {host}, or keeps its data in another folder. Paste a pairing link instead."));
    }
    if text.contains("HALYARD-NO-COMMAND") {
        return fail(format!("The t3 command was not found on {host}. Paste a pairing link instead."));
    }
    let Some((base, code)) = find_link(&text) else {
        return fail(format!("ssh {host}: {}", last_line(if out.stderr.is_empty() { &out.stdout[..] } else { &out.stderr[..] })));
    };
    if base.starts_with("https://") {
        return api::pair(&base, &base, &code, None);
    }
    let tunnel = open(host, &base)?;
    api::pair(&tunnel.base, &base, &code, Some(host))
}

#[cfg(test)]
mod tests {
    #[test]
    fn picks_the_link_its_own_machine_can_open() {
        let out = "Scan this:\n  http://100.64.0.1:3773/pair#token=AAA\n  http://127.0.0.1:3773/pair#token=BBB\n";
        assert_eq!(super::find_link(out), Some(("http://127.0.0.1:3773".into(), "BBB".into())));
        assert_eq!(super::find_link("Permission denied"), None);
    }
}
