use rstest::rstest;

use super::*;

#[rstest]
#[case("postgres://app:pw@database:5432/app")]
#[case("postgresql://app:pw@127.0.0.1:5432/app")]
#[case("postgres://app:pw@db-rw.internal:5432/app")]
#[case("postgres://app:pw@pool.example:5433/app")]
fn a_direct_url_is_accepted(#[case] url: &str) {
    assert_eq!(goes_through_pooler(url), Ok(false));
    assert_eq!(ensure_direct_url(url), Ok(()));
}

#[rstest]
#[case("postgres://app:pw@pooler:6432/app")]
#[case("postgres://app:pw@PgBouncer:6432/app")]
#[case("postgres://app:pw@pooler.users.svc.cluster.local:6432/app")]
#[case("postgres://app:pw@db.pooler.internal:5432/app")]
#[case("postgres://app:pw@pooler-ro.example:5432/app")]
#[case("postgres://app:pw@user-service-pooler:5432/app")]
#[case("postgres://app:pw@user-service-pooler-rw.users.svc:5432/app")]
#[case("postgres://app:pw@my-pgbouncer-1.example:5432/app")]
#[case("postgres://app:pw@127.0.0.1:6432/app")]
#[case("postgres://app:pw@database:6432/app")]
fn a_url_that_goes_through_the_pooler_is_refused(#[case] url: &str) {
    assert_eq!(goes_through_pooler(url), Ok(true));
    assert_eq!(ensure_direct_url(url), Err(MigrationUrlError::Pooler));
}

#[test]
fn an_unparsable_url_is_refused_as_invalid() {
    assert_eq!(
        ensure_direct_url("not a url"),
        Err(MigrationUrlError::Invalid)
    );
    assert_eq!(
        goes_through_pooler("not a url"),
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

#[rstest]
#[case("postgres://app:pw@pooler:6432/app", Some(false), false)]
#[case("postgres://app:pw@database:5432/app", Some(true), true)]
#[case("postgres://app:pw@pooler:6432/app", None, true)]
#[case("postgres://app:pw@database:5432/app", None, false)]
fn a_declared_value_overrides_the_guess(
    #[case] url: &str,
    #[case] declared: Option<bool>,
    #[case] expected: bool,
) {
    assert_eq!(is_pooled(url, declared), Ok(expected));
}

#[test]
fn a_declaration_does_not_excuse_an_unparsable_url() {
    assert_eq!(
        is_pooled("not a url", Some(false)),
        Err(MigrationUrlError::Invalid)
    );
}

#[test]
fn migrate_follows_the_declaration_over_the_host_name() {
    let pooled_name = "postgres://app:pw@pooler:6432/app";
    let direct_name = "postgres://app:pw@database:5432/app";

    assert_eq!(ensure_direct(pooled_name, Some(false)), Ok(()));
    assert_eq!(
        ensure_direct(direct_name, Some(true)),
        Err(MigrationUrlError::Pooler)
    );
    assert_eq!(
        ensure_direct(pooled_name, None),
        Err(MigrationUrlError::Pooler)
    );
}
