//! The frozen real-use set, through the engine and this machine's live
//! answers and settings, without its files, apps or the router. `sam eval`
//! runs the same set with everything.

use sam_core::engine::{Engine, Provider};
use sam_linux::host::LinuxHost;
use sam_linux::info::{Settings, SystemInfo};
use sam_linux::real_use;

#[test]
fn the_real_use_set_ranks_the_expected_row_first() {
    let cases = real_use::cases();
    assert!(cases.len() >= 25, "the set is too small");
    let engine = Engine::new();
    let providers: [&dyn Provider; 2] = [&SystemInfo, &Settings];
    let mut failures = Vec::new();
    for case in cases.iter().filter(|c| !c.live) {
        let results = engine.search(&case.query, &LinuxHost, &providers);
        let rows = engine.rank(&results, 8);
        if let Err(got) = real_use::check(case, rows.first()) {
            failures.push(format!("{:?}: expected {}, got {got}", case.query, case.expect));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
