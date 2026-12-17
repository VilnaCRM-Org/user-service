use super::{LIMITERS, find, limiter};

/// The inventory of the PHP limiters, committed next to the table.
const INVENTORY: &str = include_str!("../inventory.txt");

fn inventory() -> Vec<(&'static str, &'static str)> {
    INVENTORY
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| line.split_once(' ').unwrap())
        .collect()
}

#[test]
fn the_table_is_the_inventory_of_the_php_limiters() {
    let table: Vec<_> = LIMITERS
        .iter()
        .map(|limiter| (limiter.name, limiter.variable_prefix))
        .collect();

    assert_eq!(table, inventory());
    assert_eq!(table.len(), 29);
}

#[test]
fn the_names_are_unique() {
    let mut names: Vec<_> = LIMITERS.iter().map(|limiter| limiter.name).collect();
    names.sort_unstable();
    names.dedup();

    assert_eq!(names.len(), LIMITERS.len());
}

#[test]
fn a_limiter_has_the_two_variables_of_its_prefix() {
    let signin = find("signin_ip").unwrap();

    assert_eq!(
        signin.max_requests_variable(),
        "SIGNIN_IP_RATE_LIMIT_MAX_REQUESTS"
    );
    assert_eq!(signin.interval_variable(), "SIGNIN_IP_RATE_LIMIT_INTERVAL");
    assert_eq!(
        find("refresh_token").unwrap().max_requests_variable(),
        "OAUTH_TOKEN_RATE_LIMIT_MAX_REQUESTS"
    );
    assert!(find("nope").is_none());
}

#[test]
fn a_definition_can_be_built_at_run_time_as_well() {
    let built = limiter("custom", "CUSTOM");

    assert_eq!(
        built.max_requests_variable(),
        "CUSTOM_RATE_LIMIT_MAX_REQUESTS"
    );
    assert_eq!(built.interval_variable(), "CUSTOM_RATE_LIMIT_INTERVAL");
}
