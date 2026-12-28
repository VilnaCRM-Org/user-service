//! The in-process metric registry and its Prometheus text exposition (version 0.0.4).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Mutex, MutexGuard, PoisonError};

use shared_domain::{Counter, Gauge, Histogram, Label, Metrics};

/// Value that replaces every label value once a metric holds [`MAX_SERIES`] series: a label that
/// takes values of a caller cannot grow the registry without bound.
pub const OVERFLOW_VALUE: &str = "other";

/// Most series one metric holds.
pub const MAX_SERIES: usize = 256;

/// Name of the gauge that tells which build is running.
const BUILD_INFO: &str = "service_build_info";

type Series = Vec<String>;

const BUCKETS: usize = Histogram::BUCKETS.len();

/// Version and revision of the running build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildInfo {
    /// Release version.
    pub version: String,
    /// Source revision.
    pub revision: String,
}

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
        let mut slots = Histogram::BUCKETS.iter().zip(self.buckets.iter_mut());
        if let Some((_bound, count)) = slots.find(|(bound, _count)| value <= **bound) {
            *count = count.saturating_add(1);
        }
        self.count = self.count.saturating_add(1);
        self.sum += value;
    }
}

#[derive(Debug, Default, Clone)]
struct Registry {
    counters: BTreeMap<Counter, BTreeMap<Series, u64>>,
    gauges: BTreeMap<Gauge, BTreeMap<Series, f64>>,
    histograms: BTreeMap<Histogram, BTreeMap<Series, Observed>>,
}

/// The metrics of the catalogue, rendered as Prometheus text.
///
/// A gauge has no sample until it is first recorded, so a process that does not run a component
/// exposes no misleading zero for it.
#[derive(Debug, Default)]
pub struct PrometheusMetrics {
    build: BuildInfo,
    registry: Mutex<Registry>,
}

impl PrometheusMetrics {
    /// An empty registry of the build `build`.
    #[must_use]
    pub fn new(build: BuildInfo) -> Self {
        Self {
            build,
            registry: Mutex::default(),
        }
    }

    fn registry(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The text exposition of the build information and of every metric of the catalogue.
    #[must_use]
    pub fn render(&self) -> String {
        let snapshot = self.registry().clone();
        let build = render_build_info(&self.build);
        let counters = Counter::ALL.into_iter().map(|counter| {
            let samples = snapshot.counters.get(&counter).into_iter().flatten();
            let lines = samples.map(|(series, count)| {
                let labels = label_set(counter.labels(), series, None);
                sample(counter.name(), &labels, count)
            });
            [
                header(counter.name(), counter.help(), "counter"),
                lines.collect(),
            ]
            .concat()
        });
        let gauges = Gauge::ALL.into_iter().map(|gauge| {
            let samples = snapshot.gauges.get(&gauge).into_iter().flatten();
            let lines = samples.map(|(series, value)| {
                let labels = label_set(gauge.labels(), series, None);
                sample(gauge.name(), &labels, value)
            });
            [header(gauge.name(), gauge.help(), "gauge"), lines.collect()].concat()
        });
        let histograms = Histogram::ALL.into_iter().map(|histogram| {
            let samples = snapshot.histograms.get(&histogram).into_iter().flatten();
            let lines =
                samples.map(|(series, observed)| render_observed(histogram, series, observed));
            [
                header(histogram.name(), histogram.help(), "histogram"),
                lines.collect(),
            ]
            .concat()
        });
        std::iter::once(build)
            .chain(counters)
            .chain(gauges)
            .chain(histograms)
            .collect()
    }
}

impl Registry {
    fn count(&mut self, counter: Counter, labels: &[(Label, &str)]) {
        let series = self.counters.entry(counter).or_default();
        let count = slot(series, counter.labels(), labels);
        *count = count.saturating_add(1);
    }
}

impl Metrics for PrometheusMetrics {
    fn increment(&self, counter: Counter, labels: &[(Label, &str)]) {
        self.registry().count(counter, labels);
    }

    fn set(&self, gauge: Gauge, value: f64) {
        *slot(
            self.registry().gauges.entry(gauge).or_default(),
            gauge.labels(),
            &[],
        ) = value;
    }

    fn add(&self, gauge: Gauge, labels: &[(Label, &str)], delta: f64) {
        *slot(
            self.registry().gauges.entry(gauge).or_default(),
            gauge.labels(),
            labels,
        ) += delta;
    }

    fn observe(&self, histogram: Histogram, labels: &[(Label, &str)], value: f64) {
        slot(
            self.registry().histograms.entry(histogram).or_default(),
            histogram.labels(),
            labels,
        )
        .add(value);
    }
}

/// The value of the series that `labels` names, or of the overflow series when the metric is full.
/// The series is keyed by the values of `wanted` in its order; a label that is not given is empty.
fn slot<'map, V: Default>(
    map: &'map mut BTreeMap<Series, V>,
    wanted: &[Label],
    labels: &[(Label, &str)],
) -> &'map mut V {
    let mut series: Series = wanted
        .iter()
        .map(|wanted| {
            labels
                .iter()
                .find(|(label, _value)| label == wanted)
                .map_or_else(String::new, |(_label, value)| (*value).to_owned())
        })
        .collect();
    if !map.contains_key(&series) && map.len() >= MAX_SERIES {
        series = vec![OVERFLOW_VALUE.to_owned(); wanted.len()];
    }
    map.entry(series).or_default()
}

fn render_build_info(build: &BuildInfo) -> String {
    let labels = format!(
        "{{version=\"{}\",revision=\"{}\"}}",
        escape(&build.version),
        escape(&build.revision)
    );
    let help = "Version and revision of the running build.";
    [
        header(BUILD_INFO, help, "gauge"),
        sample(BUILD_INFO, &labels, &1),
    ]
    .concat()
}

/// The `_bucket` lines (cumulative, ending in `+Inf`), the `_sum` and the `_count` of one series.
fn render_observed(histogram: Histogram, values: &[String], observed: &Observed) -> String {
    let name = histogram.name();
    let bucket = format!("{name}_bucket");
    let mut cumulative = 0_u64;
    let mut text = String::new();
    for (bound, count) in Histogram::BUCKETS.iter().zip(observed.buckets) {
        cumulative = cumulative.saturating_add(count);
        let bound = bound.to_string();
        let labels = label_set(histogram.labels(), values, Some(&bound));
        text.push_str(&sample(&bucket, &labels, &cumulative));
    }
    let labels = label_set(histogram.labels(), values, Some("+Inf"));
    text.push_str(&sample(&bucket, &labels, &observed.count));
    let labels = label_set(histogram.labels(), values, None);
    text.push_str(&sample(&format!("{name}_sum"), &labels, &observed.sum));
    text.push_str(&sample(&format!("{name}_count"), &labels, &observed.count));
    text
}

fn header(name: &str, help: &str, kind: &str) -> String {
    format!("# HELP {name} {help}\n# TYPE {name} {kind}\n")
}

fn sample(name: &str, labels: &str, value: &dyn std::fmt::Display) -> String {
    format!("{name}{labels} {value}\n")
}

/// `{http_route="/a",le="1"}`, or nothing for a series without labels and without a bucket bound.
fn label_set(names: &[Label], values: &[String], bound: Option<&str>) -> String {
    let mut pairs = String::new();
    for (name, value) in names.iter().zip(values) {
        // Writing into a `String` cannot fail.
        let _written = write!(pairs, ",{}=\"{}\"", name.name(), escape(value));
    }
    if let Some(bound) = bound {
        let _written = write!(pairs, ",le=\"{bound}\"");
    }
    pairs
        .strip_prefix(',')
        .map_or_else(String::new, |pairs| format!("{{{pairs}}}"))
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests;
