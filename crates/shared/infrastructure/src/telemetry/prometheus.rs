//! The in-process metric registry and its Prometheus text exposition.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use shared_domain::{Counter, Gauge, Label, Metrics};

/// Value that replaces a label value once its counter holds [`MAX_SERIES`] series: a label that
/// takes user-controlled values cannot grow the registry without bound.
pub const OVERFLOW_VALUE: &str = "other";

/// Most series one counter holds.
pub const MAX_SERIES: usize = 256;

type Series = Vec<String>;

#[derive(Debug, Default, Clone)]
struct Registry {
    counters: BTreeMap<Counter, BTreeMap<Series, u64>>,
    gauges: BTreeMap<Gauge, f64>,
}

/// Counters and gauges of the catalogue, rendered as Prometheus text.
#[derive(Debug, Default)]
pub struct PrometheusMetrics {
    registry: Mutex<Registry>,
}

impl PrometheusMetrics {
    /// An empty registry: every counter without labels reads 0, every gauge reads 0.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn registry(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The Prometheus text exposition (version 0.0.4) of every metric of the catalogue.
    #[must_use]
    pub fn render(&self) -> String {
        let snapshot = self.registry().clone();
        let counters = Counter::ALL
            .into_iter()
            .map(|counter| render_counter(counter, snapshot.counters.get(&counter)));
        let gauges = Gauge::ALL.into_iter().map(|gauge| {
            let value = snapshot.gauges.get(&gauge).copied().unwrap_or_default();
            [
                header(gauge.name(), gauge.help(), "gauge"),
                sample(gauge.name(), "", &value.to_string()),
            ]
            .concat()
        });
        counters.chain(gauges).collect()
    }
}

impl Registry {
    /// Adds one to `series` of `counter`, or to the overflow series when the counter is full.
    fn count(&mut self, counter: Counter, mut series: Series) {
        let counts = self.counters.entry(counter).or_default();
        if !counts.contains_key(&series) && counts.len() >= MAX_SERIES {
            series = vec![OVERFLOW_VALUE.to_owned(); counter.labels().len()];
        }
        let count = counts.entry(series).or_default();
        *count = count.saturating_add(1);
    }
}

impl Metrics for PrometheusMetrics {
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]) {
        let series: Series = counter
            .labels()
            .iter()
            .map(|wanted| {
                labels
                    .iter()
                    .find(|(label, _value)| label == wanted)
                    .map_or_else(String::new, |(_label, value)| (*value).to_owned())
            })
            .collect();
        self.registry().count(counter, series);
    }

    fn set(&self, gauge: Gauge, value: f64) {
        self.registry().gauges.insert(gauge, value);
    }
}

fn render_counter(counter: Counter, counts: Option<&BTreeMap<Series, u64>>) -> String {
    let head = header(counter.name(), counter.help(), "counter");
    let Some(counts) = counts else {
        return if counter.labels().is_empty() {
            [head, sample(counter.name(), "", "0")].concat()
        } else {
            head
        };
    };
    let samples: String = counts
        .iter()
        .map(|(series, count)| {
            let labels = label_set(counter.labels(), series);
            sample(counter.name(), &labels, &count.to_string())
        })
        .collect();
    [head, samples].concat()
}

fn header(name: &str, help: &str, kind: &str) -> String {
    format!("# HELP {name} {help}\n# TYPE {name} {kind}\n")
}

fn sample(name: &str, labels: &str, value: &str) -> String {
    format!("{name}{labels} {value}\n")
}

/// `{endpoint="/api/users",operation="get"}`, or nothing for a counter without labels.
fn label_set(names: &[Label], values: &[String]) -> String {
    if names.is_empty() {
        return String::new();
    }
    let pairs: Vec<String> = names
        .iter()
        .zip(values)
        .map(|(name, value)| format!("{}=\"{}\"", name.name(), escape(value)))
        .collect();
    format!("{{{}}}", pairs.join(","))
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests;
