use super::*;
use crate::fakes::confidential;

async fn decide(consent: &dyn AuthorizationConsent) -> Consent {
    let owner = ResourceOwner::new("owner@example.com".to_owned());
    let client = confidential();
    consent
        .decide(&ConsentRequest {
            owner: &owner,
            client: &client,
            scopes: &[Scope::Email],
        })
        .await
}

#[tokio::test]
async fn implicit_consent_approves() {
    assert_eq!(decide(&ImplicitConsent).await, Consent::Approved);
}

#[tokio::test]
async fn denied_consent_refuses() {
    assert_eq!(decide(&DeniedConsent).await, Consent::Denied);
}
