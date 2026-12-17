use super::PoolUsage;

#[test]
fn the_connections_in_use_are_the_open_ones_that_are_not_idle() {
    let usage = PoolUsage {
        max: 10,
        open: 7,
        idle: 2,
    };

    assert_eq!(usage.in_use(), 5);
}

#[test]
fn more_idle_than_open_never_underflows() {
    let usage = PoolUsage {
        max: 10,
        open: 1,
        idle: 3,
    };

    assert_eq!(usage.in_use(), 0);
}
