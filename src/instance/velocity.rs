//! Velocity proxies: the parts of `velocity.toml` owned by the service, and the Velocity
//! section of a backend server's `config/paper-global.yml` (modern forwarding).
//!
//! A proxy lives in `instances/<proxy>/`; its backends live in
//! `instances/<proxy>/servers/<backend>/` and are hidden from the proxy's file tools.

use anyhow::{Context, Result};
use toml_edit::{Array, DocumentMut, Item, Table, value};

/// Folder inside a proxy that holds its backend servers.
pub const SERVERS_DIR: &str = "servers";
/// Modern forwarding secret, shared by the proxy and its backends.
pub const SECRET_FILE: &str = "forwarding.secret";
/// Default plugin that gives a proxy an RCON console.
pub const RCON_PLUGIN: &str = "velocircon";

/// velocity.toml values written when a proxy is created (not enforced afterwards): offline mode
/// like the Paper defaults, so test clients without a Mojang account can join.
pub const CREATE_DEFAULTS: &[(&str, bool)] = &[("online-mode", false), ("force-key-authentication", false)];

/// Apply the create-time defaults.
pub fn with_create_defaults(text: &str) -> Result<String> {
    let mut doc: DocumentMut = text.parse().context("velocity.toml is not valid TOML")?;
    for (k, v) in CREATE_DEFAULTS {
        doc[k] = value(*v);
    }
    Ok(doc.to_string())
}

/// Rewrite the service-owned parts of velocity.toml.
///
/// - `bind`: the proxy's game port (127.0.0.1 while initializing).
/// - modern forwarding with `forwarding.secret`.
/// - `[servers]`: exactly the proxy's backends at 127.0.0.1:<port>. `try` keeps the existing
///   order of backends that still exist, otherwise lists all backends.
/// - `[forced-hosts]`: entries pointing at servers that no longer exist are dropped (Velocity
///   refuses to start with them).
pub fn managed_toml(text: &str, bind: &str, backends: &[(String, u16)]) -> Result<String> {
    let mut doc: DocumentMut = text.parse().context("velocity.toml is not valid TOML")?;
    doc["bind"] = value(bind);
    doc["player-info-forwarding-mode"] = value("modern");
    doc["forwarding-secret-file"] = value(SECRET_FILE);

    let names: Vec<&str> = backends.iter().map(|(n, _)| n.as_str()).collect();
    let old_try: Vec<String> = doc
        .get("servers")
        .and_then(|s| s.get("try"))
        .and_then(|t| t.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let mut try_list: Vec<&str> = old_try
        .iter()
        .map(String::as_str)
        .filter(|n| names.contains(n))
        .collect();
    if try_list.is_empty() {
        try_list = names.clone();
    }
    let mut servers = Table::new();
    servers
        .decor_mut()
        .set_prefix("\n# Managed by ABMPT: the backend servers of this proxy (created with instance_create proxy=...).\n# Rewritten before every start; change the order of 'try' freely.\n");
    for (n, port) in backends {
        servers[n.as_str()] = value(format!("127.0.0.1:{port}"));
    }
    let mut arr = Array::new();
    for n in &try_list {
        arr.push(*n);
    }
    servers["try"] = value(arr);
    doc["servers"] = Item::Table(servers);

    if let Some(fh) = doc.get_mut("forced-hosts").and_then(Item::as_table_like_mut) {
        let keys: Vec<String> = fh.iter().map(|(k, _)| k.to_string()).collect();
        for k in keys {
            let keep: Vec<String> = fh
                .get(&k)
                .and_then(Item::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str())
                        .filter(|n| names.contains(n))
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            if keep.is_empty() {
                fh.remove(&k);
            } else {
                let mut a = Array::new();
                for n in keep {
                    a.push(n);
                }
                fh.insert(&k, value(a));
            }
        }
    }
    Ok(doc.to_string())
}

/// Set `proxies.velocity` in paper-global.yml for a backend. Returns None when nothing changes.
/// The file may not exist yet (before the first boot): Paper fills in the other defaults.
pub fn paper_global_velocity(text: &str, secret: &str) -> Result<Option<String>> {
    use serde_yaml_ng::{Mapping, Value};
    let mut root: Value = if text.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        serde_yaml_ng::from_str(text).context("config/paper-global.yml is not valid YAML")?
    };
    let want = [
        ("enabled", Value::Bool(true)),
        ("online-mode", Value::Bool(false)),
        ("secret", Value::String(secret.to_string())),
    ];
    let get_map = |v: &mut Value, k: &str| -> Result<()> {
        let m = v.as_mapping_mut().context("config/paper-global.yml: expected a mapping")?;
        if !m.get(k).is_some_and(Value::is_mapping) {
            m.insert(Value::String(k.into()), Value::Mapping(Mapping::new()));
        }
        Ok(())
    };
    get_map(&mut root, "proxies")?;
    let proxies = root.get_mut("proxies").unwrap();
    get_map(proxies, "velocity")?;
    let vel = proxies.get_mut("velocity").unwrap().as_mapping_mut().unwrap();
    let mut changed = false;
    for (k, v) in want {
        if vel.get(k) != Some(&v) {
            vel.insert(Value::String(k.into()), v);
            changed = true;
        }
    }
    if !changed {
        return Ok(None);
    }
    Ok(Some(serde_yaml_ng::to_string(&root)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: &str = r#"
config-version = "2.9"
bind = "0.0.0.0:25565"
online-mode = true
force-key-authentication = true
player-info-forwarding-mode = "NONE"
forwarding-secret-file = "forwarding.secret"

[servers]
# comment
lobby = "127.0.0.1:30066"
factions = "127.0.0.1:30067"
try = [
    "lobby"
]

[forced-hosts]
"lobby.example.com" = [
    "lobby"
]
"mixed.example.com" = ["factions", "b1"]

[advanced]
compression-threshold = 256
"#;

    #[test]
    fn rewrites_managed_parts() {
        let out = managed_toml(DEFAULT, "0.0.0.0:65001", &[("b1".into(), 65002), ("b2".into(), 65003)]).unwrap();
        let d: DocumentMut = out.parse().unwrap();
        assert_eq!(d["bind"].as_str(), Some("0.0.0.0:65001"));
        assert_eq!(d["player-info-forwarding-mode"].as_str(), Some("modern"));
        assert_eq!(d["servers"]["b1"].as_str(), Some("127.0.0.1:65002"));
        assert!(d["servers"].get("lobby").is_none());
        let tries: Vec<_> = d["servers"]["try"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(tries, ["b1", "b2"]);
        assert!(d["forced-hosts"].get("lobby.example.com").is_none());
        let mixed: Vec<_> = d["forced-hosts"]["mixed.example.com"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(mixed, ["b1"]);
        assert_eq!(d["advanced"]["compression-threshold"].as_integer(), Some(256));
        assert_eq!(d["online-mode"].as_bool(), Some(true), "not managed after create");
    }

    #[test]
    fn keeps_try_order_and_handles_no_backends() {
        let first = managed_toml(DEFAULT, "x", &[("b1".into(), 1), ("b2".into(), 2)]).unwrap();
        let swapped = first.replace("try = [\"b1\", \"b2\"]", "try = [\"b2\", \"b1\"]");
        assert_ne!(first, swapped);
        let again = managed_toml(&swapped, "x", &[("b1".into(), 1), ("b2".into(), 2), ("b3".into(), 3)]).unwrap();
        let d: DocumentMut = again.parse().unwrap();
        let tries: Vec<_> = d["servers"]["try"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(tries, ["b2", "b1"]);
        let none = managed_toml(DEFAULT, "x", &[]).unwrap();
        let d: DocumentMut = none.parse().unwrap();
        assert_eq!(d["servers"]["try"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn create_defaults_offline() {
        let d: DocumentMut = with_create_defaults(DEFAULT).unwrap().parse().unwrap();
        assert_eq!(d["online-mode"].as_bool(), Some(false));
        assert_eq!(d["force-key-authentication"].as_bool(), Some(false));
    }

    #[test]
    fn paper_global_section() {
        let out = paper_global_velocity("", "s3cret").unwrap().unwrap();
        let v: serde_yaml_ng::Value = serde_yaml_ng::from_str(&out).unwrap();
        assert_eq!(v["proxies"]["velocity"]["enabled"], serde_yaml_ng::Value::Bool(true));
        assert_eq!(v["proxies"]["velocity"]["secret"].as_str(), Some("s3cret"));
        assert!(paper_global_velocity(&out, "s3cret").unwrap().is_none());
        let existing = "_version: 31\nproxies:\n  bungee-cord:\n    online-mode: true\n  velocity:\n    enabled: false\n    online-mode: true\n    secret: ''\nmisc:\n  x: 1\n";
        let out = paper_global_velocity(existing, "abc").unwrap().unwrap();
        let v: serde_yaml_ng::Value = serde_yaml_ng::from_str(&out).unwrap();
        assert_eq!(v["misc"]["x"].as_i64(), Some(1));
        assert_eq!(v["proxies"]["bungee-cord"]["online-mode"], serde_yaml_ng::Value::Bool(true));
        assert_eq!(v["proxies"]["velocity"]["online-mode"], serde_yaml_ng::Value::Bool(false));
    }
}
