//! The in-process metric registry and its Prometheus text exposition.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use shared_domain::{Counter, Gauge, Histogram, Label, Metrics};

/// Value that replaces a label value once its counter holds [`MAX_SERIES`] series: a label that
/// takes user-controlled values cannot grow the registry without bound.
pub const OVERFLOW_VALUE: &str = "other";

/// Most series one counter or histogram holds.
pub const MAX_SERIES: usize = 256;

type Series = Vec<String>;

const BUCKETS: usize = Histogram::BUCKETS.len();

/// What one series of a histogram has seen: the observations per bucket (not cumulative), their
/// number and their sum.
#[derive(Debug, Default, Clone, Copy)]
struct Observed {
    buckets: [u64; BUCKETS],
    count: u64,
    sum: f64,
}

impl Observed {
    fn add(&mut self, value: f64) {
        let first = Histogram::BUCKETS.iter().zip(self.buckets.iter_mut());
        if let Some((_bound, count)) = first.into_iter().find(|(bound, _count)| value <= **bound) {
            *count = count.saturating_add(1);
        }
        self.count = self.count.saturating_add(1);
        self.sum += value;
    }
}

#[derive(Debug, Default, Clone)]
struct Registry {
    counters: BTreeMap<Counter, BTreeMap<Series, u64>>,
    gauges: BTreeMap<Gauge, f64>,
    histograms: BTreeMap<Histogram, BTreeMap<Series, Observed>>,
}

/// Counters and gauges of the catalogue, rendered as Prometheus text.
#[derive(Debug, Default)]
pub struct PrometheusMetrics {
    registry: Mutex<Registry>,
}

impl PrometheusMetrics {
    /// An empty registry: every counter and histogram without labels reads 0, every gauge
    /// reads 0.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn registry(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Exports the series of `counter` with `labels` at 0 from now on. An alert on the increase of
    /// a counter cannot see the first event of a series that appears with it.
    pub fn declare(&self, counter: Counter, labels: &[(Label, &str)]) {
        self.registry()
            .counters
            .entry(counter)
            .or_default()
            .entry(series_of(counter.labels(), labels))
            .or_insert(0);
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
        let histograms = Histogram::ALL
            .into_iter()
            .map(|histogram| render_histogram(histogram, snapshot.histograms.get(&histogram)));
        counters.chain(gauges).chain(histograms).collect()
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

    /// Adds `value` to `series` of `histogram`, or to the overflow series when it is full.
    fn observe(&mut self, histogram: Histogram, mut series: Series, value: f64) {
        let observed = self.histograms.entry(histogram).or_default();
        if !observed.contains_key(&series) && observed.len() >= MAX_SERIES {
            series = vec![OVERFLOW_VALUE.to_owned(); histogram.labels().len()];
        }
        observed.entry(series).or_default().add(value);
    }
}

/// The values of `wanted`, in its order, read from `labels`; a label that is not given is empty.
fn series_of(wanted: &[Label], labels: &[(Label, &str)]) -> Series {
    wanted
        .iter()
        .map(|wanted| {
            labels
                .iter()
                .find(|(label, _value)| label == wanted)
                .map_or_else(String::new, |(_label, value)| (*value).to_owned())
        })
        .collect()
}

impl Metrics for PrometheusMetrics {
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]) {
        self.registry()
            .count(counter, series_of(counter.labels(), labels));
    }

    fn observe(&self, histogram: Histogram, labels: &[(Label, &str)], value: f64) {
        self.registry()
            .observe(histogram, series_of(histogram.labels(), labels), value);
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

fn render_histogram(histogram: Histogram, series: Option<&BTreeMap<Series, Observed>>) -> String {
    let head = header(histogram.name(), histogram.help(), "histogram");
    let samples: String = match series {
        None if histogram.labels().is_empty() => {
            render_observed(histogram, &[], &Observed::default())
        }
        series => series
            .into_iter()
            .flatten()
            .map(|(values, observed)| render_observed(histogram, values, observed))
            .collect(),
    };
    [head, samples].concat()
}

/// The `_bucket` lines (cumulative, ending in `+Inf`), the `_sum` and the `_count` of one series.
fn render_observed(histogram: Histogram, values: &[String], observed: &Observed) -> String {
    let name = histogram.name();
    let bucket = format!("{name}_bucket");
    let mut cumulative = 0_u64;
    let mut text = String::new();
    for (bound, count) in Histogram::BUCKETS.iter().zip(observed.buckets) {
        cumulative = cumulative.saturating_add(count);
        let labels = label_set_with_le(histogram.labels(), values, &bound.to_string());
        text.push_str(&sample(&bucket, &labels, &cumulative.to_string()));
    }
    let labels = label_set_with_le(histogram.labels(), values, "+Inf");
    text.push_str(&sample(&bucket, &labels, &observed.count.to_string()));
    let labels = label_set(histogram.labels(), values);
    text.push_str(&sample(
        &format!("{name}_sum"),
        &labels,
        &observed.sum.to_string(),
    ));
    text.push_str(&sample(
        &format!("{name}_count"),
        &labels,
        &observed.count.to_string(),
    ));
    text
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

/// The label set with the `le` bound of a bucket after the labels of the series.
fn label_set_with_le(names: &[Label], values: &[String], bound: &str) -> String {
    let pairs: Vec<String> = names
        .iter()
        .zip(values)
        .map(|(name, value)| format!("{}=\"{}\"", name.name(), escape(value)))
        .chain(std::iter::once(format!("le=\"{bound}\"")))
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
