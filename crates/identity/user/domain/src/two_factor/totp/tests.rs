use std::time::{Duration, SystemTime};

use rstest::rstest;

use super::{TotpSetup, check_instants, is_totp_code, provisioning_uri, timestep_at, unix_seconds};

#[test]
fn a_step_is_thirty_seconds_long() {
    assert_eq!(timestep_at(0), 0);
    assert_eq!(timestep_at(29), 0);
    assert_eq!(timestep_at(30), 1);
    assert_eq!(timestep_at(59), 1);
    assert_eq!(timestep_at(u64::MAX), (u64::MAX / 30).cast_signed());
}

#[test]
fn the_window_is_the_current_and_the_previous_instant_only() {
    assert_eq!(check_instants(100), [Some(100), Some(70)]);
    assert_eq!(check_instants(30), [Some(30), Some(0)]);
    assert_eq!(check_instants(29), [Some(29), None]);
    assert_eq!(check_instants(0), [Some(0), None]);
}

#[rstest]
#[case("123456", true)]
#[case("000000", true)]
#[case("12345", false)]
#[case("1234567", false)]
#[case("12345a", false)]
#[case("1234-5", false)]
#[case("", false)]
#[case("١٢٣٤٥٦", false)]
fn a_totp_code_is_six_ascii_digits(#[case] code: &str, #[case] expected: bool) {
    assert_eq!(is_totp_code(code), expected);
}

#[test]
fn the_uri_has_the_form_of_the_php_library() {
    assert_eq!(
        provisioning_uri("VilnaCRM", "2fa-setup@test.com", "JBSWY3DPEHPK3PXP"),
        "otpauth://totp/VilnaCRM%3A2fa-setup%40test.com?issuer=VilnaCRM&secret=JBSWY3DPEHPK3PXP"
    );
}

#[test]
fn unreserved_characters_stay_and_the_rest_is_encoded_per_byte() {
    assert_eq!(
        provisioning_uri("A b", "a+b~c.d_e-f@é", "S"),
        "otpauth://totp/A%20b%3Aa%2Bb~c.d_e-f%40%C3%A9?issuer=A%20b&secret=S"
    );
}

#[test]
fn seconds_before_the_epoch_count_as_the_epoch() {
    let before = SystemTime::UNIX_EPOCH - Duration::from_secs(5);
    assert_eq!(unix_seconds(before), 0);
    assert_eq!(
        unix_seconds(SystemTime::UNIX_EPOCH + Duration::from_secs(61)),
        61
    );
}

#[test]
fn the_debug_form_of_a_setup_hides_the_secret() {
    let setup = TotpSetup {
        secret: "SECRETVALUE".to_owned(),
        otpauth_uri: "otpauth://totp/x".to_owned(),
    };
    assert!(!format!("{setup:?}").contains("SECRETVALUE"));
}

#[test]
fn a_setup_hides_the_secret_in_its_debug_output() {
    let setup = TotpSetup {
        secret: "JBSWY3DPEHPK3PXP".to_owned(),
        otpauth_uri: "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP".to_owned(),
    };

    assert_eq!(format!("{setup:?}"), "TotpSetup { .. }");
}
