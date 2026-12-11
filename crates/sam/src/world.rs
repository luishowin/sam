//! The engine and every provider, built once and shared by the panel and the
//! CLI.

use std::sync::Arc;

use sam_core::action::ActionSpec;
use sam_core::engine::{Engine, Provider, Results};
use sam_core::intent::{Intent, Source, Value};
use sam_core::rank::{Candidate, Kind};
use sam_linux::apps::AppIndex;
use sam_linux::config::Config;
use sam_linux::files::FileIndex;
use sam_linux::host::LinuxHost;
use sam_linux::info::{Settings, SystemInfo};
use sam_linux::paths::PathProvider;
use sam_linux::projects::ProjectIndex;

#[derive(Debug)]
pub enum NeedleReply {
    Candidate(Candidate),
    Clarify(String),
    No,
}

/// One router request, ready to send from any thread.
pub struct NeedleAsk {
    needle: crate::needle::Needle,
    text: String,
    tools: String,
    fingerprint: String,
}

impl NeedleAsk {
    /// Blocks for up to the client timeout. Returns the cleaned text the
    /// proposal answers, for [`World::needle_answer`].
    pub fn send(self) -> (String, Option<crate::needle::Call>) {
        let call = self.needle.propose(&self.text, &self.tools, &self.fingerprint);
        (self.text, call)
    }
}

pub struct World {
    pub engine: Engine,
    pub apps: AppIndex,
    pub projects: ProjectIndex,
    /// Shared with the threads that run file searches.
    pub files: Arc<FileIndex>,
    pub paths: PathProvider,
    pub info: SystemInfo,
    pub settings: Settings,
    needle: crate::needle::Needle,
}

impl World {
    pub fn new() -> World {
        let config = Config::load();
        let projects = ProjectIndex::new(config.project_roots(), config.projects.depth);
        let world = World {
            engine: Engine::new(),
            apps: AppIndex::new(),
            files: Arc::new(FileIndex::new(projects.clone())),
            projects,
            paths: PathProvider,
            info: SystemInfo,
            settings: Settings,
            needle: crate::needle::Needle::new(),
        };
        world.projects.refresh_if_stale();
        world
    }

    /// The synchronous half of a query: everything but files.
    pub fn search(&self, text: &str) -> Results {
        let providers: [&dyn Provider; 5] =
            [&self.apps, &self.projects, &self.paths, &self.info, &self.settings];
        self.engine.search(text, &LinuxHost, &providers)
    }

    /// What the panel lists.
    pub fn panel_rows(&self, results: &Results, limit: usize) -> Vec<Candidate> {
        self.engine.rank(results, limit)
    }

    /// Ask the local Needle sidecar for one proposal and wait for it. The
    /// panel uses [`World::needle_ask`] instead, so the wait is off its
    /// thread.
    pub fn needle_reply(&self, text: &str) -> NeedleReply {
        match self.needle_ask(text) {
            Some(ask) => {
                let (text, call) = ask.send();
                self.needle_answer(&text, call)
            }
            None => NeedleReply::No,
        }
    }

    /// Everything a router request needs, prepared here; `None` when there
    /// is not enough of a tool menu to ask with. Called on submission, not
    /// on every keystroke: a model miss must not make typing wait.
    pub fn needle_ask(&self, text: &str) -> Option<NeedleAsk> {
        let text = stt_cleanup(text);
        let specs = self.needle_tools(&text);
        if specs.len() < 3 {
            return None;
        }
        Some(NeedleAsk {
            needle: self.needle.clone(),
            tools: sam_core::schema::tools_json_for(&specs, true),
            fingerprint: self.engine.registry().schema_fingerprint(),
            text,
        })
    }

    /// What a proposal becomes: a validated candidate, a question, or
    /// nothing. Guards run here, on the caller's thread.
    pub fn needle_answer(&self, text: &str, call: Option<crate::needle::Call>) -> NeedleReply {
        let Some(call) = call else {
            return NeedleReply::No;
        };
        if contradicts(text, &call) || !grounded(text, &call) || !named(text, &call) {
            return NeedleReply::No;
        }
        self.adapt_call(&call)
    }

    fn needle_tools(&self, text: &str) -> Vec<&'static ActionSpec> {
        const FALLBACK: &[&str] = &[
            "app.launch",
            "file.open",
            "place.open",
            "search.files",
            "wifi.set",
            "bluetooth.set",
            "audio.volume_set",
            "display.brightness",
            "timer.set",
            "window.minimize",
            "probe.uptime",
        ];
        let registry = self.engine.registry();
        let mut seen: std::collections::HashSet<&'static str> = Default::default();
        let mut specs: Vec<&'static ActionSpec> = Vec::new();
        // Voice spellings and domain words the lexical ranker cannot see.
        for id in needle_hints(text) {
            if specs.len() >= 7 {
                break;
            }
            if let Some(spec) = registry.get(id)
                && seen.insert(spec.id)
            {
                specs.push(spec);
            }
        }
        for spec in registry.candidates_for(text, 7) {
            if specs.len() >= 7 {
                break;
            }
            if seen.insert(spec.id) {
                specs.push(spec);
            }
        }
        for id in FALLBACK {
            if specs.len() >= 7 {
                break;
            }
            if let Some(spec) = registry.get(id)
                && seen.insert(spec.id)
            {
                specs.push(spec);
            }
        }
        specs.truncate(7);
        specs
    }

    fn adapt_call(&self, call: &crate::needle::Call) -> NeedleReply {
        let registry = self.engine.registry();
        let intent = match call.name.as_str() {
            // The pseudo-tool: a question, not an action. The caller shows
            // it; a model must not guess and fall through to a file row.
            "clarify" => {
                const SLOTS: &[&str] = &[
                    "app", "path", "query", "duration", "time", "target", "position",
                    "level", "kelvin", "state", "place", "url", "name", "slot",
                ];
                let slot = text_arg(call, "slot").unwrap_or_else(|| "argument".into());
                let slot = if SLOTS.contains(&slot.as_str()) {
                    slot
                } else {
                    "argument".into()
                };
                return NeedleReply::Clarify(slot);
            }
            "app.launch" => {
                let Some(name) = text_arg(call, "app").or_else(|| text_arg(call, "app_id"))
                else {
                    return NeedleReply::No;
                };
                let Some(id) = self.resolve_app(&name) else {
                    return NeedleReply::No;
                };
                Intent::new("app.launch", Source::Model).arg("app_id", id)
            }
            "file.open" => {
                let Some(path) = text_arg(call, "path").or_else(|| text_arg(call, "uri"))
                else {
                    return NeedleReply::No;
                };
                let Some(uri) = self.file_uri(&path) else {
                    return NeedleReply::No;
                };
                Intent::new("file.open", Source::Model).arg("uri", uri)
            }
            "display.night_light_temperature" => {
                let Some(kelvin) = number_arg(call, "kelvin")
                    .or_else(|| number_arg(call, "temperature"))
                else {
                    return NeedleReply::No;
                };
                Intent::new("display.night_light_temperature", Source::Model)
                    .arg("temperature", kelvin)
            }
            // The model catalogue has content search; the runtime currently
            // has one file search tool. Keep the query, drop the roots.
            "search.content" => {
                let Some(query) = text_arg(call, "query") else {
                    return NeedleReply::No;
                };
                Intent::new("search.files", Source::Model).arg("query", query)
            }
            name => {
                if registry.get(name).is_none() {
                    return NeedleReply::No;
                }
                let mut intent = Intent::new(name, Source::Model);
                for (key, value) in &call.arguments {
                    let value = match value {
                        serde_json::Value::String(text) => Value::Text(text.clone()),
                        serde_json::Value::Number(number) => {
                            let Some(number) = number.as_f64() else {
                                return NeedleReply::No;
                            };
                            Value::Number(number)
                        }
                        _ => return NeedleReply::No,
                    };
                    intent = intent.arg(key, value);
                }
                intent
            }
        };
        let Ok(()) = registry.validate(intent.clone()).map(|_| ()) else {
            return NeedleReply::No;
        };
        let Some(spec) = registry.get(&intent.action) else {
            return NeedleReply::No;
        };
        NeedleReply::Candidate(Candidate {
            title: spec.title.into(),
            subtitle: "Needle".into(),
            kind: Kind::Command,
            icon: "system-search-symbolic".into(),
            score: 0.45,
            key: format!("model:{intent}"),
            intent,
            alt: None,
        })
    }

    fn resolve_app(&self, name: &str) -> Option<String> {
        let wanted = name.trim().to_lowercase();
        if wanted.is_empty() {
            return None;
        }
        let entries = self.apps.entries();
        let exact: Vec<_> = entries
            .iter()
            .filter(|app| {
                app.id.eq_ignore_ascii_case(&wanted)
                    || app.name.to_lowercase() == wanted
                    || app.tail.to_lowercase() == wanted
                    || app.exec.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(&wanted))
            })
            .collect();
        if exact.len() == 1 {
            return Some(exact[0].id.clone());
        }
        if exact.len() > 1 {
            return None;
        }
        let near: Vec<_> = entries
            .iter()
            .filter(|app| {
                app.name.to_lowercase().contains(&wanted)
                    || app.tail.to_lowercase().contains(&wanted)
                    || app
                        .exec
                        .as_deref()
                        .is_some_and(|e| e.to_lowercase().contains(&wanted))
            })
            .collect();
        (near.len() == 1).then(|| near[0].id.clone())
    }

    fn file_uri(&self, path: &str) -> Option<String> {
        if path.starts_with("file://") || path.starts_with("trash://") || path.starts_with("recent://") {
            return Some(path.to_owned());
        }
        let path = sam_linux::config::expand_home(path);
        let path = if path.is_absolute() {
            path
        } else {
            glib::home_dir().join(path)
        };
        if !path.exists() {
            return None;
        }
        glib::filename_to_uri(&path, None)
            .ok()
            .map(|uri| uri.to_string())
    }
}

/// Common STT spellings the model was not trained on. This is a proposal
/// cleanup, not a claim that Sam understood the transcript.
fn stt_cleanup(text: &str) -> String {
    let mut text = text.to_lowercase();
    for (from, to) in [
        ("why fi", "wifi"),
        ("wi fi", "wifi"),
        ("blu tooth", "bluetooth"),
        ("nite lite", "night light"),
        ("air plane", "airplane"),
        ("vol um", "volume"),
        ("brite ness", "brightness"),
        ("down loads", "downloads"),
        ("code edd itor", "code editor"),
        ("battree", "battery"),
    ] {
        text = text.replace(from, to);
    }
    text
}

/// Domain words and STT spellings that a lexical ranker misses. The model
/// still chooses; this only makes sure the right tool is on the menu.
fn needle_hints(text: &str) -> Vec<&'static str> {
    let q = text.to_lowercase();
    let mut out = Vec::new();
    let has = |needle: &str| q.contains(needle);
    if has("wifi") || has("why fi") || has("wi fi") || has("wi-fi") || has("network") {
        out.extend(["wifi.set", "probe.network"]);
    }
    if has("bluetooth") || has("blu tooth") {
        out.push("bluetooth.set");
    }
    if has("volume") || has("sound") || has("louder") || has("quieter") || has("mute") {
        out.extend(["audio.volume", "audio.volume_set", "audio.mute"]);
    }
    if has("bright") || has("screen") {
        out.extend(["display.brightness", "display.brightness_set"]);
    }
    if has("night") || has("warmth") || has("kelvin") || has("warm") {
        out.extend([
            "display.night_light",
            "display.night_light_temperature",
        ]);
    }
    if has("timer") {
        out.extend(["timer.set", "timer.cancel", "timer.list"]);
    }
    if has("alarm") {
        out.extend(["alarm.set", "alarm.cancel", "alarm.list"]);
    }
    if has("open") || has("launch") || has("start") {
        out.extend(["app.launch", "file.open", "place.open", "url.open"]);
    }
    if has("find") || has("search") {
        out.push("search.files");
    }
    if has("minimi") || has("maximi") || has("close") || has("window") || has("centre")
        || has("center") || has("move")
    {
        out.extend([
            "window.minimize",
            "window.maximize",
            "window.close",
            "window.center",
            "window.move",
        ]);
    }
    if has("battery") || has("charge") {
        out.push("probe.battery");
    }
    if has("uptime") || has("boot") || has("running") {
        out.extend(["probe.uptime", "probe.boot_history"]);
    }
    if has("disk") || has("storage") || has("space") {
        out.push("probe.disk");
    }
    if has("failed") || has("service") {
        out.push("probe.failed_services");
    }
    if has("temperature") || has("hot") {
        out.push("probe.temperature");
    }
    if has("note") {
        out.push("notes.open");
    }
    if has("calendar") || has("agenda") || has("meeting") {
        out.push("calendar.open");
    }
    if has("clock") || has("time now") {
        out.push("clock.open");
    }
    if has("terminal") || has("console") {
        out.push("terminal.open");
    }
    if has("lock") {
        out.push("system.lock");
    }
    out
}

/// The router reads the object and misses the verb: "kill chrome" comes
/// back as `app.launch chrome`, "turn wifi of" as `wifi.set on`. A proposal
/// that opens or switches on against a word that closes or switches off is
/// dropped, and the deterministic row stands.
fn contradicts(text: &str, call: &crate::needle::Call) -> bool {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |set: &[&str]| words.iter().any(|w| set.contains(w));
    let stopping = has(&[
        "kill", "close", "quit", "exit", "stop", "end", "terminate", "shut", "disable",
        "deactivate", "off", "unmute",
    ]) || words.last() == Some(&"of");
    let starting = has(&["on", "enable", "activate", "start", "mute"]);
    let opens = call.name == "app.launch" || call.name.ends_with(".open");
    let state = call.arguments.get("state").and_then(serde_json::Value::as_str);
    (opens && stopping)
        || (state == Some("on") && stopping)
        || (state == Some("off") && starting && !stopping)
}

/// Every value the router proposes must come from the request. Small
/// models fill a missing argument from the tool's own example ("what time is
/// it in tokyo" came back as an alarm at 07:30), so a number that is not in
/// the text, or a free-text value with none of its words in the text, drops
/// the proposal. Switch words (on, off, up, down) are the router's to choose,
/// and so is an app name ("open my browser" → firefox): it is resolved
/// against the installed apps, and the polarity guard covers closing.
fn grounded(text: &str, call: &crate::needle::Call) -> bool {
    const CHOICES: &[&str] = &["on", "off", "toggle", "up", "down", "next", "previous", "play", "pause"];
    let tokens = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '.')
            .map(|t| t.trim_matches('.').to_owned())
            .filter(|t| !t.is_empty())
            .collect()
    };
    let said = tokens(text);
    let number = |t: &str| t.parse::<f64>().ok();
    let said_number = |n: f64| said.iter().filter_map(|t| number(t)).any(|m| m == n);
    call.arguments.iter().all(|(name, value)| match value {
        serde_json::Value::Number(n) => n.as_f64().is_some_and(said_number),
        serde_json::Value::String(s) => {
            let parts = tokens(s);
            if matches!(name.as_str(), "app" | "app_id")
                || (parts.len() == 1 && CHOICES.contains(&parts[0].as_str()))
            {
                return true;
            }
            let numbers_said = parts
                .iter()
                .filter_map(|p| number(p))
                .all(said_number);
            let some_word_said = parts.is_empty()
                || parts.iter().any(|p| said.iter().any(|w| w == p || w.starts_with(p.as_str())));
            numbers_said && some_word_said
        }
        _ => true,
    })
}

/// Actions with nothing to ground but a word for them: a proposal needs one
/// of its words in the request. The router proposed `help.show` for "how many
/// seconds are there in twenty-four hours?".
fn named(text: &str, call: &crate::needle::Call) -> bool {
    const WORDS: &[(&str, &[&str])] = &[(
        "help.show",
        &["help", "command", "commands", "shortcut", "shortcuts", "features", "cheat", "manual"],
    )];
    let Some((_, words)) = WORDS.iter().find(|(action, _)| *action == call.name) else {
        return true;
    };
    let text = text.to_lowercase();
    text.split(|c: char| !c.is_alphanumeric())
        .any(|word| words.contains(&word))
        || text.contains("what can you do")
        || text.contains("what can sam do")
}

/// An information question ("how many…", "who was…"): on the Ask-locally
/// row it goes straight to the answer model, not the action router.
pub fn is_question(text: &str) -> bool {
    const OPENERS: &[&str] = &[
        "what", "what's", "whats", "who", "who's", "whom", "whose", "when", "where", "why",
        "which", "how",
    ];
    text.split_whitespace()
        .next()
        .is_some_and(|first| OPENERS.contains(&first.to_lowercase().trim_matches(|c: char| !c.is_alphanumeric() && c != '\'')))
}

fn text_arg(call: &crate::needle::Call, name: &str) -> Option<String> {
    call.arguments
        .get(name)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

fn number_arg(call: &crate::needle::Call, name: &str) -> Option<f64> {
    call.arguments.get(name).and_then(serde_json::Value::as_f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::needle::Call;

    fn call(name: &str, args: serde_json::Value) -> Call {
        Call {
            name: name.into(),
            arguments: args.as_object().cloned().unwrap_or_default(),
        }
    }

    #[test]
    fn polarity_errors_are_dropped() {
        let none = serde_json::json!({});
        let launch = call("app.launch", serde_json::json!({"app_id": "chrome"}));
        assert!(contradicts("kill chrome", &launch));
        assert!(contradicts("quit chrome", &launch));
        assert!(!contradicts("open chrome", &launch));
        assert!(!contradicts("chrome", &launch));

        let on = call("wifi.set", serde_json::json!({"state": "on"}));
        let off = call("wifi.set", serde_json::json!({"state": "off"}));
        assert!(contradicts("turn wifi of", &on));
        assert!(contradicts("turn wifi off", &on));
        assert!(contradicts("disable wifi", &on));
        assert!(!contradicts("turn wifi off", &off));
        assert!(contradicts("turn wifi on", &off));
        assert!(!contradicts("turn wifi on", &on));

        let mute = call("audio.mute", serde_json::json!({"state": "on"}));
        assert!(contradicts("unmute", &mute));
        assert!(!contradicts("mute the sound", &mute));
        assert!(!contradicts("how long has it been on", &call("probe.uptime", none)));
    }

    #[test]
    fn invented_values_are_dropped() {
        let alarm = call("alarm.set", serde_json::json!({"time": "07:30", "label": "Tokyo"}));
        assert!(!grounded("what time is it in tokyo", &alarm));
        assert!(grounded("wake me at 07:30", &call("alarm.set", serde_json::json!({"time": "07:30"}))));
        assert!(grounded("brighness 40", &call("display.brightness_set", serde_json::json!({"level": 40.0}))));
        assert!(!grounded("make it brighter", &call("display.brightness_set", serde_json::json!({"level": 80}))));
        assert!(grounded("turn wifi of", &call("wifi.set", serde_json::json!({"state": "off"}))));
        assert!(grounded("open chrome", &call("app.launch", serde_json::json!({"app_id": "chrome"}))));
        assert!(grounded("open my browser", &call("app.launch", serde_json::json!({"app_id": "firefox"}))));
        assert!(grounded("timer for ten minutes", &call("timer.set", serde_json::json!({"duration": "ten minutes"}))));
        assert!(!grounded("set a timer", &call("timer.set", serde_json::json!({"duration": "5 minutes"}))));
    }

    #[test]
    fn help_needs_to_be_asked_for() {
        let help = call("help.show", serde_json::json!({}));
        assert!(!named("How many seconds are there in twenty-four hours?", &help));
        assert!(named("show me the commands", &help));
        assert!(named("what can you do", &help));
        assert!(named("turn wifi off", &call("wifi.set", serde_json::json!({"state": "off"}))));
    }

    #[test]
    fn information_questions_are_recognised() {
        assert!(is_question("How many seconds are there in twenty-four hours?"));
        assert!(is_question("who was julius caesar"));
        assert!(is_question("What's the capital of Peru"));
        assert!(!is_question("make the screen dimmer"));
        assert!(!is_question("can you turn off wifi?"));
        assert!(!is_question("show me how"));
    }
}
