//! The frozen real-use set (`registry/eval/real-use.toml`): queries that went
//! wrong on a real machine, each with the row that must come first. Shared by
//! the `real_use` test, which runs it without this machine's files, and by
//! `sam eval`, which runs everything, the router included.

use std::collections::BTreeMap;

use sam_core::intent::Value;
use sam_core::rank::{Candidate, Kind};
use serde::{Deserialize, Serialize};

const CORPUS: &str = include_str!("../../../registry/eval/real-use.toml");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub query: String,
    pub expect: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, toml::Value>,
    /// Needs this machine's files: `sam eval` only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
    /// Labels from `sam review` only: the query's ID in the miss log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<u64>,
}

#[derive(Deserialize)]
struct Corpus {
    case: Vec<Case>,
}

pub fn cases() -> Vec<Case> {
    toml::from_str::<Corpus>(CORPUS)
        .expect("registry/eval/real-use.toml parses (tested)")
        .case
}

/// `Ok` if `top` is the row `case` expects; otherwise what came instead.
pub fn check(case: &Case, top: Option<&Candidate>) -> Result<(), String> {
    let Some(top) = top else {
        return Err("no rows".into());
    };
    let got = || format!("{} ({}) {}", top.title, top.kind.label(), top.intent);
    let ok = match case.expect.as_str() {
        "web" => top.key == "web-handoff",
        "file" => matches!(top.kind, Kind::File | Kind::Folder),
        ask if ask.starts_with("ask:") => top.key == ask,
        action => {
            top.intent.action == action
                && !top.key.starts_with("ask:")
                && case.args.iter().all(|(name, want)| {
                    match (top.intent.args.get(name), want) {
                        (Some(Value::Text(t)), toml::Value::String(w)) => t == w,
                        (Some(Value::Number(n)), toml::Value::Integer(w)) => *n == *w as f64,
                        (Some(Value::Number(n)), toml::Value::Float(w)) => n == w,
                        _ => false,
                    }
                })
        }
    };
    if ok { Ok(()) } else { Err(got()) }
}
