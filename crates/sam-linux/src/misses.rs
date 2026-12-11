//! The local miss log (P1): what was typed into the panel, what Sam offered,
//! and what happened next. Opt-in (`[misses] record = true`), off by default,
//! and never sent anywhere: one JSON line per query in
//! `~/.local/state/sam/queries.jsonl`, readable only by its owner, capped at
//! `max_entries`. `sam review` reads it and turns misses into labelled cases.
//!
//! Every query is kept, not only the misses, so a miss can be compared with
//! the queries that went right; [`Entry::miss`] decides which are which.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use sam_core::intent::{Intent, Value};
use sam_core::rank::Candidate;
use serde::{Deserialize, Serialize};

use crate::real_use::Case;

/// The format of one line. Bump it when a field changes meaning.
pub const VERSION: u32 = 1;
/// Rows kept per query: everything the panel can show.
const ROWS: usize = 8;
/// Earlier phrasings kept per query.
const DRAFTS: usize = 6;
/// A row at or above this score is confident (`sam_core::engine::WEAK`).
const WEAK: f32 = sam_core::engine::WEAK;

/// One query, from its first keystroke to what ended it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub v: u32,
    /// Milliseconds since the epoch when the query started; its ID.
    pub id: u64,
    /// Local time, ISO 8601.
    pub at: String,
    /// The text at the end.
    pub query: String,
    /// Earlier phrasings the person deleted on the way, oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub drafts: Vec<String>,
    /// The text came from speech.
    #[serde(skip_serializing_if = "is_false")]
    pub voice: bool,
    /// What the panel listed when the query ended, top first.
    pub rows: Vec<Shown>,
    pub outcome: Outcome,
    /// Why the panel closed without a choice: escape, outside, focus…
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dismissed: Option<String>,
    /// The row Enter or a click was on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chose: Option<Chosen>,
    /// The router, if it was asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub router: Option<Router>,
    /// The action that ran, and whether it worked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ran: Option<Ran>,
    /// How a local answer arrived: timings only, never its text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
    /// From the first keystroke to the end, in milliseconds.
    pub ms: u64,
    /// The last change added text: a deletion now leaves a draft.
    #[serde(skip)]
    growing: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The panel closed or the text was cleared without a choice.
    #[default]
    Dismissed,
    /// An action ran (or the panel handled the row itself).
    Ran,
    /// The action ran and failed.
    Failed,
    /// The action asked for a yes and did not get one.
    Cancelled,
    /// A command without its value asked for it.
    AskedValue,
    /// The router asked which value it meant.
    Clarified,
    /// The local answer model answered.
    Answered,
    /// Validation or policy refused the row.
    Refused,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Outcome::Dismissed => "dismissed",
            Outcome::Ran => "ran",
            Outcome::Failed => "failed",
            Outcome::Cancelled => "cancelled at the confirmation",
            Outcome::AskedValue => "asked for a value",
            Outcome::Clarified => "the router asked which",
            Outcome::Answered => "answered locally",
            Outcome::Refused => "refused",
        }
    }
}

/// A row as the panel showed it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shown {
    pub key: String,
    /// The row's kind as the code names it: `Info`, `File`, `Command`…
    pub kind: String,
    pub title: String,
    pub action: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, serde_json::Value>,
    pub score: f32,
}

impl Shown {
    pub fn of(candidate: &Candidate) -> Shown {
        Shown {
            key: candidate.key.clone(),
            kind: format!("{:?}", candidate.kind),
            title: candidate.title.clone(),
            action: candidate.intent.action.clone(),
            args: args_of(&candidate.intent),
            score: (candidate.score * 1000.0).round() / 1000.0,
        }
    }

    pub fn is_web(&self) -> bool {
        self.key == "web-handoff"
    }

    pub fn is_file(&self) -> bool {
        self.kind == "File" || self.kind == "Folder"
    }

    /// A row that answers by being read: nothing to choose.
    pub fn is_answer(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "Info" | "Calculation" | "Conversion" | "Definition"
        )
    }
}

fn args_of(intent: &Intent) -> BTreeMap<String, serde_json::Value> {
    intent
        .args
        .iter()
        .map(|(name, value)| {
            let value = match value {
                Value::Text(text) => serde_json::Value::from(text.as_str()),
                Value::Number(n) => serde_json::Value::from(*n),
            };
            (name.clone(), value)
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chosen {
    /// The row's place in the list, 0 for the top.
    pub index: usize,
    pub row: Shown,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Router {
    /// What the model proposed, before the guards: a tool name or nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposed: Option<String>,
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub arguments: serde_json::Map<String, serde_json::Value>,
    /// `candidate`, `clarify` or `none`: what Sam made of it.
    pub reply: String,
    /// The candidate's action, when there was one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    pub ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ran {
    pub action: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, serde_json::Value>,
    /// The router proposed it.
    #[serde(skip_serializing_if = "is_false")]
    pub model: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Ran {
    pub fn of(candidate: &Candidate, model: bool) -> Ran {
        Ran {
            action: candidate.intent.action.clone(),
            args: args_of(&candidate.intent),
            model,
            error: None,
        }
    }
}

/// How the local answer model did, for one answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    /// The model file's name.
    pub model: String,
    /// Loading the model first, when it was not loaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_ms: Option<u64>,
    /// From the request to the first visible word.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_ms: Option<u64>,
    pub total_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens_per_second: Option<f64>,
    /// Reading the prompt, as the server timed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_ms: Option<u64>,
}

/// Why a query counts as a miss. The order is the order of evidence: a
/// failure says more than a dismissal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Miss {
    /// The action ran and failed.
    Failed,
    /// A confirmation was refused: Sam proposed the wrong thing.
    Cancelled,
    /// The person chose a row below the top one.
    NotFirst,
    /// The router was asked and had nothing usable.
    Router,
    /// The person rephrased before the end; the earlier phrasing missed.
    Rephrased,
    /// Closed without a choice while nothing on top answered.
    Dismissed,
    /// Sam handed it to the web or the local model: the tail.
    Tail,
}

impl Miss {
    pub fn label(self) -> &'static str {
        match self {
            Miss::Failed => "failed",
            Miss::Cancelled => "cancelled",
            Miss::NotFirst => "not first",
            Miss::Router => "router",
            Miss::Rephrased => "rephrased",
            Miss::Dismissed => "dismissed",
            Miss::Tail => "tail",
        }
    }

    pub const ALL: [Miss; 7] = [
        Miss::Failed,
        Miss::Cancelled,
        Miss::NotFirst,
        Miss::Router,
        Miss::Rephrased,
        Miss::Dismissed,
        Miss::Tail,
    ];
}

impl Entry {
    /// A new query, started now.
    pub fn start(query: &str) -> Entry {
        let now = glib::DateTime::now_local().ok();
        Entry {
            v: VERSION,
            id: (glib::real_time() / 1000).max(0) as u64,
            at: now
                .and_then(|t| t.format_iso8601().ok())
                .map(|s| s.to_string())
                .unwrap_or_default(),
            query: query.to_owned(),
            ..Entry::default()
        }
    }

    /// Follow the text as it is typed. A deletion after typing keeps what
    /// was there as a draft, unless the final text still starts with it.
    pub fn typed(&mut self, text: &str) {
        let before = std::mem::replace(&mut self.query, text.to_owned());
        let extends = text.len() > before.len() && text.starts_with(&before);
        if !extends && self.growing && before.trim().chars().count() >= 3 {
            let draft = before.trim().to_owned();
            if !self.drafts.contains(&draft) {
                self.drafts.push(draft);
                if self.drafts.len() > DRAFTS {
                    self.drafts.remove(0);
                }
            }
        }
        self.growing = extends;
    }

    pub fn show(&mut self, rows: &[Candidate]) {
        self.rows = rows.iter().take(ROWS).map(Shown::of).collect();
    }

    pub fn choose(&mut self, index: usize, candidate: &Candidate) {
        self.chose = Some(Chosen {
            index,
            row: Shown::of(candidate),
        });
    }

    /// Drafts that are not on the way to the final text: real rephrasings,
    /// not a word typed in two goes.
    pub fn rephrasings(&self) -> Vec<&str> {
        let end = self.query.trim().to_lowercase();
        self.drafts
            .iter()
            .map(String::as_str)
            .filter(|draft| {
                let draft = draft.to_lowercase();
                !end.starts_with(&draft) && !draft.starts_with(&end)
            })
            .collect()
    }

    /// Whether this query went wrong, and the strongest reason why.
    pub fn miss(&self) -> Option<Miss> {
        if self.query.trim().is_empty() {
            return None;
        }
        match self.outcome {
            Outcome::Failed | Outcome::Refused => return Some(Miss::Failed),
            Outcome::Cancelled => return Some(Miss::Cancelled),
            _ => {}
        }
        if self.chose.as_ref().is_some_and(|c| c.index > 0 && !c.row.is_web()) {
            return Some(Miss::NotFirst);
        }
        if let Some(router) = &self.router
            && router.reply != "candidate"
            && self.outcome != Outcome::Answered
        {
            return Some(Miss::Router);
        }
        if !self.rephrasings().is_empty() {
            return Some(Miss::Rephrased);
        }
        let top = self.rows.first();
        if self.outcome == Outcome::Dismissed {
            // An answer the person read, then closed, is not a miss.
            let read = top.is_some_and(|t| t.is_answer() && t.score >= WEAK);
            return (!read).then_some(Miss::Dismissed);
        }
        let handed_off = self.outcome == Outcome::Answered
            || self.chose.as_ref().is_some_and(|c| c.row.is_web());
        handed_off.then_some(Miss::Tail)
    }
}

/// Where the log is written, capped.
pub struct Recorder {
    path: PathBuf,
    max: usize,
    lines: std::cell::Cell<Option<usize>>,
}

pub fn log_path() -> PathBuf {
    glib::user_state_dir().join("sam").join("queries.jsonl")
}

/// Where `sam review` keeps labels: the cases it wrote and the queries it
/// was told to skip.
pub fn labels_path() -> PathBuf {
    glib::user_data_dir().join("sam").join("review.toml")
}

impl Recorder {
    /// `None` unless the config turns recording on.
    pub fn from_config(config: &crate::config::Config) -> Option<Recorder> {
        config.misses.record.then(|| Recorder::at(log_path(), config.misses.max_entries))
    }

    pub fn at(path: PathBuf, max: usize) -> Recorder {
        Recorder {
            path,
            max: max.max(1),
            lines: std::cell::Cell::new(None),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Adds one line. Past the cap by a tenth, the oldest lines go.
    pub fn record(&self, entry: &Entry) -> Result<(), String> {
        if entry.query.trim().is_empty() {
            return Ok(());
        }
        let line = serde_json::to_string(entry).map_err(|e| e.to_string())?;
        if let Some(dir) = self.path.parent() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&self.path)
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        writeln!(file, "{line}").map_err(|e| format!("{}: {e}", self.path.display()))?;
        let lines = match self.lines.get() {
            Some(n) => n + 1,
            None => count_lines(&self.path),
        };
        self.lines.set(Some(lines));
        if lines > self.max + self.max / 10 {
            self.lines.set(Some(trim(&self.path, self.max)?));
        }
        Ok(())
    }
}

fn count_lines(path: &Path) -> usize {
    File::open(path).map_or(0, |f| BufReader::new(f).lines().count())
}

/// Keeps the newest `keep` lines.
fn trim(path: &Path, keep: usize) -> Result<usize, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let lines: Vec<&str> = text.lines().collect();
    let kept = &lines[lines.len().saturating_sub(keep)..];
    let tmp = path.with_extension("jsonl.tmp");
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    for line in kept {
        writeln!(file, "{line}").map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(kept.len())
}

/// Every entry in the log, oldest first. Lines that do not parse are
/// skipped and counted.
pub fn read(path: &Path) -> (Vec<Entry>, usize) {
    let Ok(file) = File::open(path) else {
        return (Vec::new(), 0);
    };
    let mut bad = 0;
    let entries = BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| {
            serde_json::from_str::<Entry>(&line)
                .map_err(|_| bad += 1)
                .ok()
        })
        .collect();
    (entries, bad)
}

/// What `sam review` has decided so far.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Labels {
    pub case: Vec<Case>,
    pub skip: Vec<Skip>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skip {
    pub seen: u64,
}

impl Labels {
    pub fn load(path: &Path) -> Result<Labels, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Labels::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// The IDs of every reviewed query, labelled or skipped.
    pub fn seen(&self) -> std::collections::HashSet<u64> {
        self.case
            .iter()
            .filter_map(|c| c.seen)
            .chain(self.skip.iter().map(|s| s.seen))
            .collect()
    }
}

const LABELS_HEADER: &str = "\
# Labels from `sam review`: queries from the local miss log, each with the
# row that should have come first. Same format as registry/eval/real-use.toml,
# plus `seen`, the query's ID in the log. `sam eval` runs these too.
";

/// Appends a labelled case, or a skip, to the labels file.
pub fn append_label(path: &Path, case: Option<&Case>, seen: u64) -> Result<(), String> {
    #[derive(Serialize)]
    struct One<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        case: Option<[&'a Case; 1]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        skip: Option<[Skip; 1]>,
    }
    let one = match case {
        Some(case) => One {
            case: Some([case]),
            skip: None,
        },
        None => One {
            case: None,
            skip: Some([Skip { seen }]),
        },
    };
    let block = toml::to_string(&one).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let fresh = !path.exists();
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if fresh {
        writeln!(file, "{LABELS_HEADER}").map_err(|e| e.to_string())?;
    }
    writeln!(file, "{block}").map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_core::intent::Source;
    use sam_core::rank::Kind;

    fn row(key: &str, kind: Kind, action: &str, score: f32) -> Candidate {
        Candidate {
            title: key.into(),
            subtitle: String::new(),
            kind,
            icon: String::new(),
            score,
            key: key.into(),
            intent: Intent::new(action, Source::Provider).arg("state", "off"),
            alt: None,
        }
    }

    fn entry(query: &str) -> Entry {
        let mut e = Entry::start(query);
        e.id = 1;
        e
    }

    #[test]
    fn deleting_keeps_the_earlier_phrasing() {
        let mut e = entry("");
        for text in ["t", "tu", "turn wifi of", "turn wifi", "turn wifi off"] {
            e.typed(text);
        }
        // "turn wifi" is on the way to "turn wifi off", so only the
        // deleted phrasing with the typo counts as a rephrasing.
        assert_eq!(e.drafts, ["turn wifi of"]);
        assert_eq!(e.rephrasings(), Vec::<&str>::new());

        let mut e = entry("");
        for text in ["kill chrome", "kill", "", "close chrome"] {
            e.typed(text);
        }
        assert_eq!(e.drafts, ["kill chrome"]);
        assert_eq!(e.rephrasings(), ["kill chrome"]);
        assert_eq!(e.miss(), Some(Miss::Rephrased));
    }

    #[test]
    fn a_read_answer_is_not_a_miss_but_an_unanswered_close_is() {
        let mut e = entry("what time is it");
        e.show(&[row("info:time", Kind::Info, "info.copy", 0.95)]);
        assert_eq!(e.miss(), None);

        let mut e = entry("make it quieter");
        e.show(&[row("file:x", Kind::File, "file.open", 0.32)]);
        assert_eq!(e.miss(), Some(Miss::Dismissed));
    }

    #[test]
    fn misses_are_ranked_by_evidence() {
        let rows = [
            row("a", Kind::Command, "wifi.set", 0.9),
            row("b", Kind::Setting, "settings.open", 0.5),
        ];
        let mut e = entry("turn wifi off");
        e.show(&rows);
        e.choose(1, &rows[1]);
        e.outcome = Outcome::Ran;
        assert_eq!(e.miss(), Some(Miss::NotFirst));
        e.outcome = Outcome::Failed;
        assert_eq!(e.miss(), Some(Miss::Failed));

        let mut e = entry("turn wifi off");
        e.show(&rows);
        e.choose(0, &rows[0]);
        e.outcome = Outcome::Ran;
        assert_eq!(e.miss(), None);

        let web = row("web-handoff", Kind::Search, "url.open", 0.34);
        let mut e = entry("who won the election");
        e.show(std::slice::from_ref(&web));
        e.choose(0, &web);
        e.router = Some(Router {
            reply: "none".into(),
            ..Router::default()
        });
        e.outcome = Outcome::Ran;
        assert_eq!(e.miss(), Some(Miss::Router));
        e.router = None;
        assert_eq!(e.miss(), Some(Miss::Tail));
    }

    #[test]
    fn the_log_round_trips_and_keeps_to_its_cap() {
        let dir = std::env::temp_dir().join(format!("sam-misses-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("queries.jsonl");
        let recorder = Recorder::at(path.clone(), 10);
        for n in 0..25u64 {
            let mut e = entry(&format!("query {n}"));
            e.id = n;
            e.show(&[row("a", Kind::Command, "wifi.set", 0.9)]);
            recorder.record(&e).unwrap();
        }
        recorder.record(&entry("  ")).unwrap();
        let (entries, bad) = read(&path);
        assert_eq!(bad, 0);
        assert!(entries.len() <= 11, "{} lines", entries.len());
        assert_eq!(entries.last().unwrap().query, "query 24");
        assert_eq!(entries.last().unwrap().rows[0].args["state"], "off");
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        let labels = dir.join("review.toml");
        let case = Case {
            query: "turn wifi of".into(),
            expect: "wifi.set".into(),
            args: [("state".to_owned(), toml::Value::String("off".into()))].into(),
            live: false,
            seen: Some(7),
        };
        append_label(&labels, Some(&case), 7).unwrap();
        append_label(&labels, None, 8).unwrap();
        let loaded = Labels::load(&labels).unwrap();
        assert_eq!(loaded.case.len(), 1);
        assert_eq!(loaded.case[0].args["state"].as_str(), Some("off"));
        assert_eq!(loaded.seen(), [7, 8].into());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
