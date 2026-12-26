use rstest::rstest;

use test_support::keys::AUTHORITY_PEM;

use super::*;

fn settings(url: &str, lockout: &str, ssl_ca_file: &str) -> ValkeySettings {
    let mut collector = read::Collector::default();
    ValkeySettings::parse(
        &mut collector,
        &ValkeyArgs {
            url: Some(url.to_owned()),
            lockout_url: Some(lockout.to_owned()),
            ssl_ca_file: Some(ssl_ca_file.to_owned()),
            ..ValkeyArgs::default()
        },
    )
    .unwrap()
}

/// The path of a new file with `content`; `name` keeps the files of the tests apart.
fn file(name: &str, content: &str) -> String {
    let path = std::env::temp_dir().join(format!(
        "valkey-authority-{}-{name}.crt",
        std::process::id()
    ));
    std::fs::write(&path, content).unwrap();
    path.to_str().unwrap().to_owned()
}

#[rstest]
#[case("rediss://cache:6379/0", "")]
#[case("rediss+sentinel://a:26379,b:26379/valkey", "")]
#[case("redis://cache:6379/0", "rediss://lockout:6379/0")]
fn a_tls_url_takes_the_named_authority(#[case] url: &str, #[case] lockout: &str) {
    let pem = AUTHORITY_PEM;
    let path = file(&format!("valid-{}", url.len()), pem);

    assert_eq!(
        settings(url, lockout, &path).ca_pem(),
        Ok(Some(pem.as_bytes().to_vec()))
    );
    assert_eq!(settings(url, lockout, "").ca_pem(), Ok(None));
}

#[test]
fn an_authority_file_without_a_certificate_names_the_variable_and_not_the_path() {
    let empty = file("empty", "no certificate");
    for path in [empty.as_str(), "/nonexistent/ca.crt"] {
        let (variable, reason) = settings("rediss://cache:6379/0", "", path)
            .ca_pem()
            .unwrap_err();

        assert_eq!(variable, "VALKEY_SSL_CA_FILE");
        assert!(!reason.contains(path));
    }
}

#[test]
fn a_connection_without_tls_does_not_read_the_authority() {
    let plain = settings("redis://cache:6379/0", "", "/nonexistent/ca.crt");

    assert_eq!(plain.ca_pem(), Ok(None));
}
