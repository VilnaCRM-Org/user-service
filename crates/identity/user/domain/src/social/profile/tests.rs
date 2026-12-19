use super::SocialProfile;

#[test]
fn a_profile_compares_by_every_field() {
    let profile = SocialProfile {
        provider_id: "42".to_owned(),
        email: "ada@example.com".to_owned(),
        name: "Ada".to_owned(),
        email_verified: true,
    };
    assert_eq!(profile.clone(), profile);
    assert_ne!(
        SocialProfile {
            email_verified: false,
            ..profile.clone()
        },
        profile
    );
}
