use rstest::rstest;

use super::*;

#[rstest]
#[case("postgres://app:pw@database:5432/app")]
#[case("postgresql://app:pw@127.0.0.1:5432/app")]
#[case("postgres://app:pw@db.pooler.internal:5432/app")]
#[case("postgres://app:pw@pooler-ro.example:5432/app")]
fn a_direct_url_is_accepted(#[case] url: &str) {
    assert_eq!(ensure_direct_url(url), Ok(()));
}

#[rstest]
#[case("postgres://app:pw@pooler:6432/app")]
#[case("postgres://app:pw@PgBouncer:6432/app")]
#[case("postgres://app:pw@pooler.users.svc.cluster.local:6432/app")]
fn a_url_whose_host_is_the_pooler_is_refused(#[case] url: &str) {
    assert_eq!(ensure_direct_url(url), Err(MigrationUrlError::Pooler));
}

#[test]
fn an_unparsable_url_is_refused_as_invalid() {
    assert_eq!(
        ensure_direct_url("not a url"),
        Err(MigrationUrlError::Invalid)
    );
}

#[test]
fn the_refusals_name_no_part_of_the_url() {
    let text = MigrationUrlError::Pooler.to_string();

    assert!(!text.contains("postgres"));
    assert!(
        MigrationUrlError::Invalid
            .to_string()
            .contains("not a valid")
    );
}
