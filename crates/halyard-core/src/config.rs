//! What Halyard keeps on this machine: the servers it is signed in to, and how it looks.

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde_json::{Value, json};

use crate::json::Json;

#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub id: String,
    pub name: String,
    /// Where the server answers, as `ssh` sees it when that is set.
    pub base: String,
    pub token: String,
    /// The SSH host whose tunnel leads to `base`, or empty.
    pub ssh: String,
}

#[derive(Clone, Debug, Default)]
pub struct Config {
    pub servers: Vec<Server>,
    /// The id of the server to open first.
    pub last: String,
    /// Everything else: theme, sizes, the last model used.
    pub prefs: Value,
}

pub fn dir() -> PathBuf {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = var("HALYARD_HOME") {
        return d;
    }
    let home = var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_else(|| ".".into());
    match std::env::consts::OS {
        "macos" => home.join("Library/Application Support/Halyard"),
        "windows" => var("APPDATA").unwrap_or(home).join("Halyard"),
        _ => var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join("halyard"),
    }
}

impl Config {
    pub fn load(dir: &Path) -> Config {
        let Ok(bytes) = fs::read(dir.join("config.json")) else { return Config::default() };
        let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let servers = v.list("servers").iter().map(|s| Server { id: s.s("id").into(), name: s.s("name").into(), base: s.s("base").into(), token: s.s("token").into(), ssh: s.s("ssh").into() });
        Config { servers: servers.filter(|s| !s.id.is_empty() && !s.base.is_empty()).collect(), last: v.s("last").into(), prefs: v.get("prefs").cloned().unwrap_or(Value::Null) }
    }

    /// Writes the file whole, readable by this user only: it holds sign-ins.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let servers: Vec<Value> = self.servers.iter().map(|s| json!({"id": s.id, "name": s.name, "base": s.base, "token": s.token, "ssh": s.ssh})).collect();
        let text = serde_json::to_string_pretty(&json!({"servers": servers, "last": self.last, "prefs": self.prefs}))?;
        fs::create_dir_all(dir)?;
        // Named for this process, so two open copies of the app never write the same file.
        let temp = dir.join(format!("config.json.{}", std::process::id()));
        let _ = fs::remove_file(&temp);
        let mut open = fs::OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        io::Write::write_all(&mut open.open(&temp)?, text.as_bytes())?;
        fs::rename(temp, dir.join("config.json"))
    }

    pub fn put(&mut self, server: Server) {
        self.last = server.id.clone();
        match self.servers.iter_mut().find(|s| s.id == server.id) {
            Some(s) => *s = server,
            None => self.servers.push(server),
        }
    }

    pub fn set_pref(&mut self, key: &str, value: Value) {
        if !self.prefs.is_object() {
            self.prefs = json!({});
        }
        self.prefs[key] = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_config_loads_back_and_stays_private() {
        let dir = std::env::temp_dir().join(format!("halyard-config-{}", crate::uuid()));
        let mut c = Config::default();
        c.put(Server { id: "a".into(), name: "Box".into(), base: "http://127.0.0.1:3773".into(), token: "t".into(), ssh: "me@box".into() });
        c.set_pref("theme", "dark".into());
        c.save(&dir).unwrap();
        c.save(&dir).unwrap();
        let back = Config::load(&dir);
        assert_eq!((back.servers, back.last.as_str(), back.prefs.s("theme")), (c.servers, "a", "dark"));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(dir.join("config.json")).unwrap().permissions()) & 0o777, 0o600);
        fs::remove_dir_all(dir).unwrap();
    }
}
