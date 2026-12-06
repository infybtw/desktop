//! Loads optional build-time defaults from `.env` (or shell env) into `option_env!`.

use std::env;
use std::fs;
use std::path::Path;

const BUILD_ENV_KEYS: &[&str] = &[
    "TWIR_ORIGIN",
    "TWIR_OAUTH_CLIENT_ID",
    "TWIR_DISCORD_APP_ID",
    "TWIR_UPDATE_URL",
];

fn main() {
    println!("cargo::rerun-if-changed=.env");
    for key in BUILD_ENV_KEYS {
        println!("cargo::rerun-if-env-changed={key}");
    }

    let dotenv_values = load_dotenv(Path::new(".env"));

    for &key in BUILD_ENV_KEYS {
        let value = env::var(key)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| dotenv_values.get(key).cloned());
        if let Some(val) = value {
            println!("cargo::rustc-env={key}={val}");
        }
    }
}

fn load_dotenv(path: &Path) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let Ok(contents) = fs::read_to_string(path) else {
        return map;
    };
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim().trim_matches('"').trim_matches('\'').trim();
        if !key.is_empty() && !val.is_empty() {
            map.insert(key.to_owned(), val.to_owned());
        }
    }
    map
}
