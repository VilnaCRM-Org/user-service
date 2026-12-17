//! Feature flags over OFREP.

use std::time::Duration;

use super::catalogue::{Fallback, group};
use super::read;

group! {
    /// The arguments of the feature-flag group.
    FlagsArgs, FlagsSettings, FLAGS {
        ofrep_url: Option<String> = "FEATURE_FLAGS_OFREP_URL" "feature-flags-ofrep-url", Fallback::Value(""), read::optional_http_url,
            "Base URL of the OFREP flag relay; every flag takes its default when empty";
        timeout: Duration = "FEATURE_FLAGS_TIMEOUT" "feature-flags-timeout", Fallback::Value("200ms"), read::humantime,
            "Timeout of one flag evaluation";
    }
}
