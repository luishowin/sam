//! `~/.config/sam/config.toml` — optional; everything has a default.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub projects: Projects,
    pub voice: Voice,
    pub answer: Answer,
    pub misses: Misses,
}

/// The local miss log (`sam review`): every panel query, what Sam offered
/// and what happened next. Off by default; nothing leaves the machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Misses {
    pub record: bool,
    /// The newest this many queries are kept.
    pub max_entries: usize,
}

impl Default for Misses {
    fn default() -> Self {
        Misses {
            record: false,
            max_entries: 20_000,
        }
    }
}

/// Tier 3: an answer-only local model for general questions. It writes text
/// for the answer card and nothing else. Off until `model` names a GGUF file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Answer {
    /// A GGUF chat model. Empty means off; `~` is expanded.
    pub model: String,
    /// The llama.cpp server binary: a path, or a name looked up on `PATH`.
    pub server: String,
    /// Stop the server after this many idle seconds; 0 keeps it running.
    pub idle_unload_seconds: u64,
    /// 0 means half the available cores.
    pub threads: usize,
}

impl Default for Answer {
    fn default() -> Self {
        Answer {
            model: String::new(),
            server: "llama-server".into(),
            idle_unload_seconds: 60,
            threads: 0,
        }
    }
}

impl Answer {
    /// The model file, if one is configured and present.
    pub fn model_path(&self) -> Option<PathBuf> {
        if self.model.trim().is_empty() {
            return None;
        }
        Some(expand_home(self.model.trim())).filter(|path| path.is_file())
    }

    /// The server binary, if it can be found.
    pub fn server_path(&self) -> Option<PathBuf> {
        let server = expand_home(self.server.trim());
        if server.components().count() > 1 {
            return server.is_file().then_some(server);
        }
        std::env::var_os("PATH")?
            .to_str()?
            .split(':')
            .map(|dir| Path::new(dir).join(&server))
            .find(|path| path.is_file())
    }

    pub fn threads(&self) -> usize {
        if self.threads > 0 {
            self.threads
        } else {
            std::thread::available_parallelism().map_or(4, |n| (usize::from(n) / 2).max(1))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Projects {
    pub roots: Vec<String>,
    pub depth: usize,
}

impl Default for Projects {
    fn default() -> Self {
        Projects {
            roots: [
                "~/Documents/GitHub",
                "~/Documents/github",
                "~/Projects",
                "~/Desktop",
                "~/src",
                "~/code",
            ]
            .map(String::from)
            .to_vec(),
            depth: 3,
        }
    }
}

/// Local speech input. English only, offline, no model in the fast path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Voice {
    /// Whether the panel starts the speech worker at all.
    pub enabled: bool,
    /// "lazy" loads on first press and unloads when idle (~1 s to load,
    /// ~225 MB while loaded); "eager" loads at service start and stays;
    /// "off" never loads.
    pub mode: String,
    /// Run a confident voice result immediately; risky actions still ask.
    pub auto_run: bool,
    /// Directory under `~/.local/share/sam/models` holding Moonshine.
    pub model: String,
    /// 0 means every available core.
    pub threads: usize,
    /// The longest Sam will listen for, in seconds.
    pub max_seconds: u64,
    /// Silence after speech before the utterance ends, in milliseconds.
    pub silence_ms: u64,
    /// In lazy mode, unload the speech model after this many idle seconds.
    /// 0 keeps it loaded once the first press has loaded it.
    pub idle_unload_seconds: u64,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            enabled: true,
            mode: "lazy".into(),
            auto_run: true,
            model: "moonshine-streaming".into(),
            threads: 0,
            max_seconds: 15,
            silence_ms: 900,
            idle_unload_seconds: 120,
        }
    }
}

impl Voice {
    pub fn model_path(&self) -> PathBuf {
        let path = expand_home(&self.model);
        if path.is_absolute() {
            path
        } else {
            models_dir().join(path)
        }
    }

    pub fn threads(&self) -> usize {
        if self.threads > 0 {
            self.threads
        } else {
            std::thread::available_parallelism().map_or(4, Into::into)
        }
    }
}

/// Where speech models live. They are data, not settings.
pub fn models_dir() -> PathBuf {
    glib::user_data_dir().join("sam").join("models")
}

impl Config {
    pub fn path() -> PathBuf {
        glib::user_config_dir().join("sam").join("config.toml")
    }

    pub fn load() -> Config {
        let path = Config::path();
        match std::fs::read_to_string(&path) {
            Ok(text) => Config::parse(&text).unwrap_or_else(|e| {
                crate::log::warn(
                    "config-ignored",
                    None,
                    format_args!("the config file does not parse, so the defaults apply: {e}"),
                );
                Config::default()
            }),
            Err(_) => Config::default(),
        }
    }

    pub fn parse(text: &str) -> Result<Config, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Config::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The effective mode, treating `enabled = false` as off.
    pub fn voice_mode(&self) -> &str {
        if !self.voice.enabled {
            "off"
        } else {
            match self.voice.mode.as_str() {
                "eager" | "lazy" | "off" => self.voice.mode.as_str(),
                _ => "lazy",
            }
        }
    }

    /// The project roots that exist, with `~` expanded.
    pub fn project_roots(&self) -> Vec<PathBuf> {
        self.projects
            .roots
            .iter()
            .map(|r| expand_home(r))
            .filter(|p| p.is_dir())
            .collect()
    }
}

pub fn expand_home(path: &str) -> PathBuf {
    if path == "~" {
        return glib::home_dir();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return glib::home_dir().join(rest);
    }
    PathBuf::from(path)
}

/// `~/Documents/a` → `~/Documents/a`.
pub fn tilde(path: &Path) -> String {
    let home = glib::home_dir();
    match path.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_defaults_to_lazy_and_enabled() {
        let config = Config::default();
        assert!(config.voice.enabled);
        assert_eq!(config.voice_mode(), "lazy");
        assert_eq!(config.voice.idle_unload_seconds, 120);
    }

    #[test]
    fn voice_model_is_resolved_below_the_models_directory() {
        let config = Config::default();
        let path = config.voice.model_path();
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("moonshine-streaming")
        );
        assert!(path.starts_with(models_dir()));
    }

    #[test]
    fn an_unknown_mode_falls_back_to_lazy() {
        let mut config = Config::default();
        config.voice.mode = "sometimes".into();
        assert_eq!(config.voice_mode(), "lazy");
    }

    #[test]
    fn the_answer_model_is_off_by_default() {
        let config = Config::default();
        assert_eq!(config.answer.model_path(), None);
        let config = Config::parse("[answer]\nmodel = \"/no/such/model.gguf\"\n").unwrap();
        assert_eq!(config.answer.model_path(), None);
        assert_eq!(config.answer.idle_unload_seconds, 60);
    }

    #[test]
    fn the_miss_log_is_off_by_default() {
        assert!(!Config::default().misses.record);
        let config = Config::parse("[misses]\nrecord = true\n").unwrap();
        assert!(config.misses.record);
        assert_eq!(config.misses.max_entries, 20_000);
    }

    #[test]
    fn disabling_voice_forces_off() {
        let mut config = Config::default();
        config.voice.mode = "eager".into();
        config.voice.enabled = false;
        assert_eq!(config.voice_mode(), "off");
    }
}
