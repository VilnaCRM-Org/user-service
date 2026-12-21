//! End-to-end suite: the Gherkin runner for the feature files of the repository.
//!
//! Every `.feature` file under `features/` runs; there is no allow-list. A step that is undefined or skipped fails the
//! run, also in a scenario tagged `@allow.skipped`.

#[cfg(test)]
mod steps;
#[cfg(test)]
mod world;

use cucumber::writer::Stats as _;
use cucumber::{World as _, runner::basic::ScenarioType};
use world::AppWorld;

const FEATURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../features");

#[tokio::main]
async fn main() {
    world::drop_leftover_databases().await;
    let writer = AppWorld::cucumber()
        .max_concurrent_scenarios(8)
        // A scenario that compares response times runs alone: the password hashing of the scenarios
        // that run beside it would otherwise show up as a difference in time (NFR-01).
        .which_scenario(|_feature, _rule, scenario| {
            if scenario
                .steps
                .iter()
                .any(|step| step.value.contains("response time"))
            {
                ScenarioType::Serial
            } else {
                ScenarioType::Concurrent
            }
        })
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
        .filter_run(FEATURES, |_feature, _rule, _scenario| true)
        .await;
    // `run_and_exit` would end the run before the template can be dropped, so its check is made here.
    world::drop_template_database().await;
    assert!(
        !writer.execution_has_failed(),
        "{} step(s) failed, {} parsing error(s), {} hook error(s)",
        writer.failed_steps(),
        writer.parsing_errors(),
        writer.hook_errors()
    );
}
