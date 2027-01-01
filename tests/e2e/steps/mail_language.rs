//! Steps of `mail_language.feature`: the language of a mail and of the page that its link opens.
//!
//! No mail relay runs here. A step opens the sealed intents that the requests of the scenario
//! queued, with the key of the mail group, and renders the one it looks for as the relay does.
#![expect(
    clippy::needless_pass_by_value,
    reason = "cucumber fixes the step signature: the captured arguments arrive by value"
)]

use std::sync::Arc;
use std::time::Duration;

use cucumber::then;
use shared_domain::Uuid;
use shared_domain::port::mail::{DeliveryKey, MailRenderer as _, RenderedMail};
use shared_infrastructure::i18n::CatalogueTranslator;
use shared_infrastructure::mail::payload::{associated_data, decode};
use shared_infrastructure::mail::{PayloadCipher, TemplateRenderer};
use sqlx::Row as _;
use sqlx::postgres::PgRow;

use crate::world::{AppWorld, base_config};

/// How long a step waits for a mail: a reset mail is stored after its request was answered.
const MAIL_WAIT: Duration = Duration::from_secs(10);

/// The mail of `row` as its receiver gets it.
fn rendered(row: &PgRow, cipher: &PayloadCipher, renderer: &TemplateRenderer) -> RenderedMail {
    let key = DeliveryKey {
        event_id: Uuid::from_uuid(row.get("event_id")),
        event_type: row.get("event_type"),
        subscriber: row.get("subscriber"),
        role: row.get("role"),
    };
    let opened = cipher
        .open(row.get("payload"), &associated_data(&key))
        .expect("the payload opens with the key of the mail group");
    let intent = decode(&opened, key, None).expect("the payload is a mail intent");
    renderer
        .render(&intent, row.get("message_id"))
        .expect("the mail renders")
}

/// Every mail that the requests of the scenario queued.
async fn queued(world: &mut AppWorld) -> Vec<RenderedMail> {
    let cipher = PayloadCipher::new(base_config().mail.payload_encryption_key.expose());
    let translator = CatalogueTranslator::embedded().expect("the catalogue is complete");
    let renderer = TemplateRenderer::new(Arc::new(translator)).expect("the templates compile");
    let mut connection = world.connect().await;
    sqlx::query(
        "SELECT event_id, event_type, subscriber, role, message_id, payload FROM mail_deliveries",
    )
    .fetch_all(&mut connection)
    .await
    .expect("the mail deliveries are readable")
    .iter()
    .map(|row| rendered(row, &cipher, &renderer))
    .collect()
}

/// The mail to `recipient` with `subject`, waited for until `MAIL_WAIT` has passed.
async fn mail_to(world: &mut AppWorld, recipient: &str, subject: &str) -> RenderedMail {
    let deadline = tokio::time::Instant::now().checked_add(MAIL_WAIT).unwrap();
    loop {
        let mails = queued(world).await;
        let found = mails
            .iter()
            .find(|mail| mail.to == recipient && mail.subject == subject);
        if let Some(mail) = found {
            return mail.clone();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "no mail to {recipient} with the subject {subject}, only {:?}",
            mails
                .iter()
                .map(|mail| (&mail.to, &mail.subject))
                .collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[then(
    expr = "a mail to {string} with the subject {string} should be ordered in language {string}"
)]
async fn mail_is_ordered_in_language(
    world: &mut AppWorld,
    recipient: String,
    subject: String,
    language: String,
) {
    let mail = mail_to(world, &recipient, &subject).await;
    assert!(
        mail.html.contains(&format!("lang=\"{language}\"")),
        "the HTML of the mail to {recipient} does not name the language {language}"
    );
    world.mail = Some(mail);
}

#[then(expr = "the link of the mail should open the page {string} in language {string}")]
fn link_opens_the_page_in_language(world: &mut AppWorld, page: String, language: String) {
    let mail = world.mail.take().expect("a step found the mail first");
    let start = format!("{page}?token=");
    let (_, rest) = mail
        .text
        .split_once(&start)
        .unwrap_or_else(|| panic!("the mail to {} has no link to {page}", mail.to));
    let query: String = rest
        .chars()
        .take_while(|symbol| !symbol.is_whitespace())
        .collect();
    let (token, others) = query.split_once('&').unwrap_or((&query, ""));
    assert_ne!(token, "", "the link carries its token");
    assert_eq!(others, format!("lang={language}"));
}
