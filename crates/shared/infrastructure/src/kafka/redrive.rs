//! The source of `service redrive`: a member of a group of its own that reads a dead-letter topic.
//!
//! The group commits only the messages that were republished, so a second redrive starts behind
//! them, and a dry run commits nothing, so it can be repeated.

use super::KafkaSettings;
use super::consumer::{KrafkaSource, SourceConfig};

/// The most dead letters one poll hands out.
const MAX_RECORDS: u16 = 100;

/// The configuration of the source of `dead_letter_topic` for the redrive group `group`.
fn source_config(group: &str, dead_letter_topic: &str) -> SourceConfig {
    SourceConfig {
        group: group.to_owned(),
        topics: vec![dead_letter_topic.to_owned()],
        max_records: MAX_RECORDS,
    }
}

/// The source of the dead-letter topic `dead_letter_topic` for the redrive group `group`.
#[must_use]
pub fn dead_letter_source(
    settings: KafkaSettings,
    group: &str,
    dead_letter_topic: &str,
) -> KrafkaSource {
    KrafkaSource::new(settings, source_config(group, dead_letter_topic))
}

#[cfg(test)]
mod tests;
