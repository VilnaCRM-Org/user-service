//! End-to-end suite: the Gherkin runner for the feature files of the repository.
//!
//! The files that `enabled-features.txt` lists run, and so does every file that `pending-features.txt` does not list:
//! only a PHP file whose story has not landed waits there. A step that is undefined or skipped fails the run for a
//! file that runs, and the run prints how many files wait.

#[cfg(test)]
mod steps;
#[cfg(test)]
mod world;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use cucumber::World as _;
use world::AppWorld;

const FEATURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../features");
const ENABLED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/enabled-features.txt");
const PENDING: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/pending-features.txt");

/// The file names of `text`: one per line, blank lines and `#` comments left out.
fn listed(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// The names of the `.feature` files of `directory`.
fn feature_files(directory: &str) -> BTreeSet<String> {
    fs::read_dir(directory)
        .expect("the features directory is readable")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".feature"))
        .collect()
}

/// The files of one list; a listed file that does not exist stops the run.
fn list(path: &str, name: &str, available: &BTreeSet<String>) -> BTreeSet<String> {
    let listed = listed(&fs::read_to_string(path).unwrap_or_else(|_| panic!("{name} is readable")));
    let missing: Vec<&String> = listed.difference(available).collect();
    assert!(
        missing.is_empty(),
        "{name} lists files that do not exist in features/: {missing:?}"
    );
    listed
}

/// The files that run: the enabled ones and every one that is not pending.
fn enabled(available: &BTreeSet<String>) -> BTreeSet<String> {
    let enabled = list(ENABLED, "enabled-features.txt", available);
    let pending = list(PENDING, "pending-features.txt", available);
    available
        .iter()
        .filter(|name| enabled.contains(*name) || !pending.contains(*name))
        .cloned()
        .collect()
}

#[tokio::main]
async fn main() {
    let available = feature_files(FEATURES);
    let enabled = enabled(&available);
    println!(
        "e2e: {} of {} feature files run, {} wait for their story",
        enabled.len(),
        available.len(),
        available.len().saturating_sub(enabled.len())
    );
    world::drop_leftover_databases().await;
    AppWorld::cucumber()
        .max_concurrent_scenarios(8)
        // Every skipped step fails the run, also in a scenario, rule or feature tagged `@allow.skipped`,
        // which the plain `fail_on_skipped()` would let pass (FR55). A step without a definition is
        // skipped, so it fails the run too.
        .fail_on_skipped_with(|_feature, _rule, _scenario| true)
        .after(|_feature, _rule, _scenario, _event, world| {
            Box::pin(async move {
                if let Some(world) = world {
                    world.drop_database().await;
                }
            })
        })
        .filter_run_and_exit(FEATURES, move |feature, _rule, _scenario| {
            feature
                .path
                .as_deref()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .is_some_and(|name| enabled.contains(name))
        })
        .await;
}
