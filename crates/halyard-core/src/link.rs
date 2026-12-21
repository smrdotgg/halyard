//! What a person can paste to reach a server: a pairing link, an app link, an address with a
//! code, or an SSH host.

use url::Url;

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// An address and the one-time code that signs in to it.
    Pairing { base: String, code: String },
    /// A machine to ask over SSH.
    Ssh(String),
}

fn param(query: &str, name: &str) -> Option<String> {
    url::form_urlencoded::parse(query.as_bytes()).find(|(k, _)| k == name).map(|(_, v)| v.into_owned()).filter(|v| !v.is_empty())
}

/// `scheme://host:port` of an address, adding `http://` to a bare `host:port`.
pub fn origin(input: &str) -> Option<String> {
    let input = input.trim();
    let full = if input.contains("://") { input.to_owned() } else { format!("http://{input}") };
    let url = Url::parse(&full).ok()?;
    // Credentials in an address would be saved with it.
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{}://{host}:{port}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    })
}

/// Whether ssh reads this as a host and never as an option or a command.
pub fn is_ssh_host(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || "_.@:%+-".contains(c))
}

pub fn parse(input: &str) -> Result<Target, String> {
    let input = input.trim();
    let unknown = || "Paste a pairing link, or type an SSH host such as me@my-server.".to_owned();
    if input.is_empty() {
        return Err(unknown());
    }
    if let Some(rest) = input.strip_prefix("t3code://") {
        let inner = rest.split_once('?').and_then(|(_, q)| param(q, "pairingUrl")).ok_or_else(unknown)?;
        return if inner.starts_with("t3code://") { Err(unknown()) } else { parse(&inner) };
    }
    if let Some(host) = input.strip_prefix("ssh ").or_else(|| input.strip_prefix("ssh://")) {
        let host = host.trim().trim_end_matches('/');
        return if is_ssh_host(host) { Ok(Target::Ssh(host.into())) } else { Err(format!("“{host}” is not an SSH host.")) };
    }
    let words: Vec<&str> = input.split_whitespace().collect();
    if let [address, code] = words[..] {
        let base = origin(address).ok_or_else(unknown)?;
        return Ok(Target::Pairing { base, code: code.into() });
    }
    if words.len() > 1 {
        return Err(unknown());
    }
    let (before, hash) = input.split_once('#').unwrap_or((input, ""));
    let query = before.split_once('?').map_or("", |(_, q)| q);
    if let Some(code) = param(hash, "token").or_else(|| param(query, "token")) {
        let base = origin(&param(query, "host").unwrap_or_else(|| input.to_owned())).ok_or_else(unknown)?;
        return Ok(Target::Pairing { base, code });
    }
    if input.contains("://") {
        return Err("That address has no pairing code. Run “t3 pair” on the server and paste the link it prints.".into());
    }
    if is_ssh_host(input) { Ok(Target::Ssh(input.into())) } else { Err(unknown()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairing(base: &str, code: &str) -> Result<Target, String> {
        Ok(Target::Pairing { base: base.into(), code: code.into() })
    }

    #[test]
    fn reads_every_form_of_pairing_link() {
        assert_eq!(parse("http://10.0.0.5:3773/pair#token=ABC123"), pairing("http://10.0.0.5:3773", "ABC123"));
        assert_eq!(parse("https://app.example/pair?host=https%3A%2F%2Fbox.example.ts.net#token=XY"), pairing("https://box.example.ts.net", "XY"));
        assert_eq!(parse("t3code://pair?pairingUrl=http%3A%2F%2Fbox%3A3773%2Fpair%23token%3DQ1"), pairing("http://box:3773", "Q1"));
        assert_eq!(parse(" box:3773  CODE9 "), pairing("http://box:3773", "CODE9"));
    }

    #[test]
    fn reads_ssh_hosts_and_refuses_options() {
        assert_eq!(parse("me@box"), Ok(Target::Ssh("me@box".into())));
        assert_eq!(parse("ssh dev-box"), Ok(Target::Ssh("dev-box".into())));
        assert!(parse("ssh -oProxyCommand=evil").is_err());
        assert!(parse("-oProxyCommand=evil").is_err());
        assert!(parse("http://box:3773").unwrap_err().contains("no pairing code"));
        assert!(parse("http://me:secret@box/pair#token=A").is_err());
    }
}
