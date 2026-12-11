//! `sam review`: walk the local miss log and turn each miss into a labelled
//! case, the row that should have come first. Labels go to
//! `~/.local/share/sam/review.toml` in the real-use format, so `sam eval`
//! can run them and the next router training set can start from them.

use std::collections::BTreeMap;
use std::process::ExitCode;

use sam_linux::config::Config;
use sam_linux::misses::{self, Entry, Labels, Miss, Outcome};
use sam_linux::real_use::{self, Case};

use crate::cli::{flag, option, prompt, restart_service, search_all, usage};
use crate::world::World;

/// The P1 exit gate: labelled misses before P2 starts.
const GOAL: usize = 150;

const HELP: &str = "\
  ↵            accept the suggestion in brackets
  web          the web handoff should come first
  file         a file or folder row
  ask:ACTION   the command, asking for its missing value
  ACTION k=v…  that action, with those arguments (audio.volume direction=down;
               an underscore in a value is a space)
  now          the row Sam puts first today is the right one
  s            skip: not a miss, or not worth a case
  n            next: decide later
  q            quit";

pub fn review(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("on") => switch(true),
        Some("off") => switch(false),
        Some("--stats") => stats(),
        Some("--list") => list(flag(args, "--all"), args),
        Some("--clear") => clear(flag(args, "--yes")),
        Some("--path") => {
            println!("{}", misses::log_path().display());
            println!("{}", misses::labels_path().display());
            ExitCode::SUCCESS
        }
        None => walk(),
        Some(other) => usage(&format!("review: unknown argument {other:?}")),
    }
}

fn switch(on: bool) -> ExitCode {
    let mut config = Config::load();
    config.misses.record = on;
    if let Err(e) = config.save() {
        eprintln!("sam: {e}");
        return ExitCode::FAILURE;
    }
    if on {
        println!(
            "The miss log is on: every panel query goes to {}, readable only by you,\n\
             newest {} kept. Nothing leaves this machine. {}",
            misses::log_path().display(),
            config.misses.max_entries,
            restart_service()
        );
    } else {
        println!(
            "The miss log is off. What it recorded stays until `sam review --clear`. {}",
            restart_service()
        );
    }
    ExitCode::SUCCESS
}

struct Loaded {
    entries: Vec<Entry>,
    bad: usize,
    labels: Labels,
}

fn load() -> Result<Loaded, String> {
    let (entries, bad) = misses::read(&misses::log_path());
    let labels = Labels::load(&misses::labels_path())?;
    Ok(Loaded {
        entries,
        bad,
        labels,
    })
}

fn stats() -> ExitCode {
    let config = Config::load();
    let loaded = match load() {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("sam: {e}");
            return ExitCode::FAILURE;
        }
    };
    let seen = loaded.labels.seen();
    println!(
        "Miss log: {} · {}",
        if config.misses.record { "recording" } else { "off (sam review on)" },
        misses::log_path().display()
    );
    let entries = &loaded.entries;
    if let (Some(first), Some(last)) = (entries.first(), entries.last()) {
        println!(
            "{} queries from {} to {}{}",
            entries.len(),
            day(&first.at),
            day(&last.at),
            if loaded.bad > 0 {
                format!(" ({} unreadable lines skipped)", loaded.bad)
            } else {
                String::new()
            }
        );
    } else {
        println!("No queries recorded yet.");
    }

    let mut outcomes: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in entries {
        *outcomes.entry(entry.outcome.label()).or_default() += 1;
    }
    for (label, n) in &outcomes {
        println!("  {n:>5}  {label}");
    }
    let voice = entries.iter().filter(|e| e.voice).count();
    let asked = entries.iter().filter(|e| e.router.is_some()).count();
    println!("  {voice:>5}  by voice · {asked} asked the router");

    answer_stats(entries);

    let missed: Vec<(Miss, &Entry)> = entries
        .iter()
        .filter_map(|e| e.miss().map(|m| (m, e)))
        .collect();
    println!("\nMisses: {}", missed.len());
    for kind in Miss::ALL {
        let n = missed.iter().filter(|(m, _)| *m == kind).count();
        if n > 0 {
            println!("  {n:>5}  {}", kind.label());
        }
    }
    let labelled = loaded.labels.case.len();
    let todo = missed.iter().filter(|(_, e)| !seen.contains(&e.id)).count();
    println!(
        "\nLabelled {labelled} · skipped {} · to review {todo} · goal {GOAL} labelled ({}%)",
        loaded.labels.skip.len(),
        (labelled * 100 / GOAL).min(100)
    );
    ExitCode::SUCCESS
}

fn list(all: bool, args: &[String]) -> ExitCode {
    let limit = match option::<usize>(args, "--limit") {
        Ok(limit) => limit.unwrap_or(50),
        Err(e) => return usage(&e),
    };
    let loaded = match load() {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("sam: {e}");
            return ExitCode::FAILURE;
        }
    };
    let seen = loaded.labels.seen();
    let shown: Vec<&Entry> = loaded
        .entries
        .iter()
        .rev()
        .filter(|e| all || e.miss().is_some())
        .take(limit)
        .collect();
    for entry in shown.iter().rev() {
        let miss = entry.miss().map_or("", Miss::label);
        let mark = if seen.contains(&entry.id) { "✓" } else { " " };
        let top = entry
            .rows
            .first()
            .map_or_else(|| "—".to_owned(), |r| format!("{} ({})", r.title, r.kind));
        println!(
            "{mark} {:<16} {:<10} {:<40} → {}",
            short_time(&entry.at),
            miss,
            quote(&entry.query, 38),
            top
        );
    }
    if shown.is_empty() {
        println!("Nothing to list. `sam review --stats` says whether the log is on.");
    }
    ExitCode::SUCCESS
}

fn clear(yes: bool) -> ExitCode {
    let path = misses::log_path();
    if !path.exists() {
        println!("The miss log is already empty.");
        return ExitCode::SUCCESS;
    }
    if !yes {
        let answer = prompt(&format!(
            "Delete every recorded query in {}? Labels in review.toml stay. [y/N] ",
            path.display()
        ));
        if !matches!(answer.to_lowercase().as_str(), "y" | "yes") {
            println!("Kept.");
            return ExitCode::SUCCESS;
        }
    }
    match std::fs::remove_file(&path) {
        Ok(()) => {
            println!("Deleted. {}", restart_service());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("sam: {}: {e}", path.display());
            ExitCode::FAILURE
        }
    }
}

/// The interactive walk, newest first.
fn walk() -> ExitCode {
    let loaded = match load() {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("sam: {e}");
            return ExitCode::FAILURE;
        }
    };
    let seen = loaded.labels.seen();
    let todo: Vec<(Miss, &Entry)> = loaded
        .entries
        .iter()
        .rev()
        .filter(|e| !seen.contains(&e.id))
        .filter_map(|e| e.miss().map(|m| (m, e)))
        .collect();
    if todo.is_empty() {
        if loaded.entries.is_empty() && !Config::load().misses.record {
            println!("Nothing recorded: the miss log is off. `sam review on` starts it.");
        } else {
            println!("No misses to review. `sam review --stats` has the totals.");
        }
        return ExitCode::SUCCESS;
    }
    println!(
        "{} misses to review, newest first. Type ? for the answers it takes.\n",
        todo.len()
    );
    let world = World::new();
    world.projects.refresh_now();
    let path = misses::labels_path();
    let mut labelled = loaded.labels.case.len();
    for (n, (miss, entry)) in todo.iter().enumerate() {
        let now = show(n + 1, todo.len(), *miss, entry, &world);
        let suggestion = suggest(entry);
        let case = loop {
            let hint = suggestion
                .as_ref()
                .map_or_else(String::new, |c| format!(" [{}]", describe(c)));
            let answer = prompt(&format!("Should come first?{hint} "));
            match answer.as_str() {
                "?" | "h" | "help" => println!("{HELP}"),
                "q" | "quit" => {
                    println!("\nLabelled {labelled} of {GOAL}. Labels: {}", path.display());
                    return ExitCode::SUCCESS;
                }
                "n" | "next" => break None,
                "s" | "skip" => {
                    if let Err(e) = misses::append_label(&path, None, entry.id) {
                        eprintln!("sam: {e}");
                        return ExitCode::FAILURE;
                    }
                    break None;
                }
                "now" => match &now {
                    Some(row) => break Some(from_row(&entry.query, &misses::Shown::of(row))),
                    None => println!("  Sam lists nothing for this today"),
                },
                "" => match &suggestion {
                    Some(case) => break Some(case.clone()),
                    None => println!("  no suggestion here; type ? for the answers it takes"),
                },
                typed => match parse(typed, &entry.query, &world) {
                    Ok(case) => break Some(case),
                    Err(e) => println!("  {e}"),
                },
            }
        };
        let Some(mut case) = case else {
            println!();
            continue;
        };
        case.seen = Some(entry.id);
        if let Err(e) = misses::append_label(&path, Some(&case), entry.id) {
            eprintln!("sam: {e}");
            return ExitCode::FAILURE;
        }
        labelled += 1;
        verdict(&case, &world);
        // An earlier phrasing that missed wants the same row.
        for draft in entry.rephrasings() {
            let answer = prompt(&format!("  Also label the earlier “{draft}” the same? [Y/n] "));
            if matches!(answer.to_lowercase().as_str(), "" | "y" | "yes") {
                let mut also = case.clone();
                also.query = draft.to_owned();
                also.seen = None;
                if let Err(e) = misses::append_label(&path, Some(&also), entry.id) {
                    eprintln!("sam: {e}");
                    return ExitCode::FAILURE;
                }
                labelled += 1;
                verdict(&also, &world);
            }
        }
        println!();
    }
    println!("All reviewed. Labelled {labelled} of {GOAL}. Labels: {}", path.display());
    ExitCode::SUCCESS
}

/// Prints one query; returns the row Sam puts first for it today.
fn show(
    n: usize,
    of: usize,
    miss: Miss,
    entry: &Entry,
    world: &World,
) -> Option<sam_core::rank::Candidate> {
    println!(
        "[{n}/{of}] {} · {} · {}{}",
        miss.label(),
        short_time(&entry.at),
        entry.outcome.label(),
        if entry.voice { " · by voice" } else { "" }
    );
    println!("  “{}”", entry.query);
    for draft in &entry.drafts {
        println!("  typed first: “{draft}”");
    }
    for (i, row) in entry.rows.iter().take(5).enumerate() {
        let chosen = entry.chose.as_ref().is_some_and(|c| c.index == i);
        println!(
            "  {} {}. {:<34} {:<11} {:<16} {:.2}",
            if chosen { "▸" } else { " " },
            i + 1,
            clip(&row.title, 34),
            row.kind,
            row.action,
            row.score
        );
    }
    if entry.rows.is_empty() {
        println!("    (no rows were recorded)");
    }
    if let Some(router) = &entry.router {
        let args = if router.arguments.is_empty() {
            String::new()
        } else {
            format!(" {}", serde_json::Value::Object(router.arguments.clone()))
        };
        println!(
            "  router: {}{args} → {} ({} ms)",
            router.proposed.as_deref().unwrap_or("nothing"),
            router.reply,
            router.ms
        );
    }
    if let Some(ran) = &entry.ran {
        println!(
            "  ran: {}{}{}",
            ran.action,
            if ran.model { " (router)" } else { "" },
            ran.error
                .as_ref()
                .map_or_else(String::new, |e| format!(" — failed: {e}"))
        );
    }
    if let Some(answer) = &entry.answer {
        println!("  answer: {}", answer_facts(answer));
    }
    if let Some(why) = &entry.dismissed {
        println!("  closed: {why}");
    }
    let timed = search_all(world, &entry.query);
    let rows = world.panel_rows(&timed.results, 8);
    match rows.first() {
        Some(top) => println!(
            "  Sam now: {} ({}) {} {:.2}",
            clip(&top.title, 40),
            top.kind.label(),
            top.intent.action,
            top.score
        ),
        None => println!("  Sam now: no rows"),
    }
    rows.into_iter().next()
}

/// After a label: does Sam already put that row first, without the router?
fn verdict(case: &Case, world: &World) {
    let timed = search_all(world, &case.query);
    let rows = world.panel_rows(&timed.results, 8);
    match real_use::check(case, rows.first()) {
        Ok(()) => println!("  saved · Sam already gets “{}” right", case.query),
        Err(got) => println!("  saved · still a miss: Sam puts {got} first"),
    }
}

/// What the person's own choice says should have come first.
fn suggest(entry: &Entry) -> Option<Case> {
    let case = |expect: &str, args: BTreeMap<String, toml::Value>| Case {
        query: entry.query.trim().to_owned(),
        expect: expect.to_owned(),
        args,
        live: false,
        seen: None,
    };
    match entry.outcome {
        Outcome::Answered => return Some(case("web", BTreeMap::new())),
        Outcome::Failed | Outcome::Cancelled | Outcome::Refused | Outcome::Dismissed => {
            return None;
        }
        Outcome::Ran | Outcome::AskedValue | Outcome::Clarified => {}
    }
    let chose = &entry.chose.as_ref()?.row;
    if chose.is_web() || chose.is_file() || chose.key.starts_with("ask:") {
        return Some(from_row(&entry.query, chose));
    }
    if entry.outcome != Outcome::Ran {
        return None;
    }
    // The router's proposal, if it is what ran; otherwise the chosen row.
    let (action, args) = match &entry.ran {
        Some(ran) if ran.model => (ran.action.as_str(), &ran.args),
        _ => (chose.action.as_str(), &chose.args),
    };
    if action.is_empty() || action == "answer.local" {
        return None;
    }
    Some(case(action, label_args(action, args)))
}

/// The case that says this row should come first.
fn from_row(query: &str, row: &misses::Shown) -> Case {
    let (expect, args) = if row.is_web() {
        ("web".to_owned(), BTreeMap::new())
    } else if row.is_file() {
        ("file".to_owned(), BTreeMap::new())
    } else if row.key.starts_with("ask:") {
        (row.key.clone(), BTreeMap::new())
    } else {
        (row.action.clone(), label_args(&row.action, &row.args))
    };
    Case {
        query: query.trim().to_owned(),
        live: expect == "file",
        expect,
        args,
        seen: None,
    }
}

/// Arguments worth checking: short ones, and never a live answer's text.
fn label_args(
    action: &str,
    args: &BTreeMap<String, serde_json::Value>,
) -> BTreeMap<String, toml::Value> {
    args.iter()
        .filter(|(name, _)| !(action == "info.copy" && name.as_str() == "text"))
        .filter_map(|(name, value)| {
            let value = match value {
                serde_json::Value::String(s) if s.chars().count() <= 60 => {
                    toml::Value::String(s.clone())
                }
                serde_json::Value::Number(n) => match n.as_f64() {
                    Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => toml::Value::Integer(f as i64),
                    Some(f) => toml::Value::Float(f),
                    None => return None,
                },
                _ => return None,
            };
            Some((name.clone(), value))
        })
        .collect()
}

/// `web`, `file`, `ask:ACTION` or `ACTION k=v …`.
fn parse(typed: &str, query: &str, world: &World) -> Result<Case, String> {
    let mut words = typed.split_whitespace();
    let expect = words.next().unwrap_or_default().to_owned();
    let registry = world.engine.registry();
    let action = expect.strip_prefix("ask:").unwrap_or(&expect);
    if !matches!(expect.as_str(), "web" | "file") && registry.get(action).is_none() {
        return Err(format!(
            "{action:?} is not an action (sam schema lists them), nor web or file"
        ));
    }
    let mut args = BTreeMap::new();
    for word in words {
        let Some((name, value)) = word.split_once('=') else {
            return Err(format!("{word:?} is not name=value"));
        };
        let value = if let Ok(n) = value.parse::<i64>() {
            toml::Value::Integer(n)
        } else if let Ok(f) = value.parse::<f64>() {
            toml::Value::Float(f)
        } else {
            toml::Value::String(value.replace('_', " "))
        };
        args.insert(name.to_owned(), value);
    }
    Ok(Case {
        query: query.trim().to_owned(),
        live: expect == "file",
        expect,
        args,
        seen: None,
    })
}

fn describe(case: &Case) -> String {
    let mut text = case.expect.clone();
    for (name, value) in &case.args {
        let value = match value {
            toml::Value::String(s) => s.replace(' ', "_"),
            other => other.to_string(),
        };
        text.push_str(&format!(" {name}={value}"));
    }
    text
}

/// "gemma4-e2b · loaded 1.8 s · first word 1.0 s · 4.0 s in all · 12.2 tokens/s"
fn answer_facts(answer: &misses::Answer) -> String {
    let mut facts = vec![answer.model.clone()];
    if let Some(ms) = answer.load_ms {
        facts.push(format!("loaded {:.1} s", ms as f64 / 1000.0));
    }
    if let Some(ms) = answer.first_ms {
        facts.push(format!("first word {:.1} s", ms as f64 / 1000.0));
    }
    facts.push(format!("{:.1} s in all", answer.total_ms as f64 / 1000.0));
    if let Some(rate) = answer.tokens_per_second {
        facts.push(format!("{rate:.1} tokens/s"));
    }
    facts.join(" · ")
}

/// Local answers against the budget: the first word within 5 s, counted
/// from Enter, so a cold load counts too.
fn answer_stats(entries: &[Entry]) {
    const BUDGET_MS: u64 = 5000;
    let answers: Vec<&misses::Answer> = entries.iter().filter_map(|e| e.answer.as_ref()).collect();
    if answers.is_empty() {
        return;
    }
    let mut waits: Vec<u64> = answers
        .iter()
        .filter_map(|a| a.first_ms.map(|first| first + a.load_ms.unwrap_or(0)))
        .collect();
    waits.sort_unstable();
    let mut rates: Vec<f64> = answers.iter().filter_map(|a| a.tokens_per_second).collect();
    rates.sort_by(f64::total_cmp);
    let within = waits.iter().filter(|w| **w <= BUDGET_MS).count();
    let cold = answers.iter().filter(|a| a.load_ms.is_some()).count();
    let median = |v: &[u64]| v.get(v.len() / 2).copied().unwrap_or(0);
    println!(
        "\nLocal answers: {} ({cold} with a cold load) · first word p50 {:.1} s, worst {:.1} s · \
         {within} of {} within 5 s",
        answers.len(),
        median(&waits) as f64 / 1000.0,
        waits.last().copied().unwrap_or(0) as f64 / 1000.0,
        waits.len()
    );
    if let Some(rate) = rates.get(rates.len() / 2) {
        println!("  streaming p50 {rate:.1} tokens/s, slowest {:.1}", rates[0]);
    }
}

fn day(at: &str) -> &str {
    at.get(..10).unwrap_or(at)
}

fn short_time(at: &str) -> String {
    at.get(..16).unwrap_or(at).replace('T', " ")
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let cut: String = text.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn quote(text: &str, max: usize) -> String {
    format!("“{}”", clip(text, max))
}

/// Labelled cases, for `sam eval`.
pub fn labelled_cases() -> Vec<Case> {
    Labels::load(&misses::labels_path())
        .map(|labels| labels.case)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_linux::misses::{Chosen, Ran, Shown};

    fn shown(key: &str, kind: &str, action: &str) -> Shown {
        Shown {
            key: key.into(),
            kind: kind.into(),
            title: key.into(),
            action: action.into(),
            ..Shown::default()
        }
    }

    #[test]
    fn the_suggestion_follows_what_the_person_chose() {
        let mut entry = Entry::default();
        entry.query = "make it quieter ".into();
        entry.outcome = Outcome::Ran;
        let mut row = shown("cmd:volume", "Command", "volume.set");
        row.args.insert("level".into(), serde_json::json!(20.0));
        entry.chose = Some(Chosen { index: 2, row });
        entry.ran = Some(Ran {
            action: "volume.set".into(),
            ..Ran::default()
        });
        let case = suggest(&entry).unwrap();
        assert_eq!(case.query, "make it quieter");
        assert_eq!(describe(&case), "volume.set level=20");

        entry.chose = Some(Chosen {
            index: 3,
            row: shown("web-handoff", "Search", "url.open"),
        });
        assert_eq!(suggest(&entry).unwrap().expect, "web");

        entry.outcome = Outcome::Dismissed;
        assert!(suggest(&entry).is_none());
    }

    #[test]
    fn info_answers_are_labelled_by_title_not_by_their_live_text() {
        let args = [
            ("title".to_owned(), serde_json::json!("Memory")),
            ("text".to_owned(), serde_json::json!("15 GB")),
        ]
        .into();
        let labelled = label_args("info.copy", &args);
        assert_eq!(labelled.len(), 1);
        assert_eq!(labelled["title"].as_str(), Some("Memory"));
    }
}
