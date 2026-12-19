use super::configuration;
use crate::cli::ServeArgs;
use crate::config::{AppEnv, Config};

fn config(app_env: &str, open_gate: bool) -> Config {
    let mut args = ServeArgs {
        app_env: Some("test".to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    let mut config = Config::from_args(args).unwrap();
    config.app_env = if app_env == "prod" {
        AppEnv::Prod
    } else {
        AppEnv::Test
    };
    config.passkey.production_traffic_enabled = open_gate;
    config.passkey.production_monitoring_ready = open_gate;
    config
}

#[test]
fn the_development_defaults_are_a_valid_relying_party() {
    assert!(configuration(&config("test", false)).is_ok());
}

#[test]
fn a_production_service_with_a_closed_gate_keeps_the_development_defaults() {
    assert!(configuration(&config("prod", false)).is_ok());
}

#[test]
fn an_open_production_gate_applies_the_production_rules() {
    assert!(configuration(&config("prod", true)).is_err());
}

#[test]
fn an_open_gate_outside_production_applies_no_production_rules() {
    assert!(configuration(&config("test", true)).is_ok());
}
