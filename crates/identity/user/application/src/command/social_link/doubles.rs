//! Doubles of the ports of the social link, and a handler assembled from them.

use crate::command::sign_in::doubles::RecordedAudit;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use shared_domain::port::outbox::OutboxMessage;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::InMemoryUsers;
use user_domain::social::{
    EventsFailed, SocialEventSink, SocialFlowError, SocialProfile, SocialProvider,
    SocialProviderClient, SocialProviders,
};

use super::events::SocialEvents;
use super::{CompleteSocialLink, SocialLinkHandler, SocialLinkPorts, StartSocialLink};
use crate::command::social_sign_in::doubles::{Flows, MemoryIdentities, ScriptedProvider, profile};
use crate::command::two_factor::doubles::{
    CLIENT, ENCRYPTED, FoundSession, MemoryStore, TOPIC, now, session_aged, user_record,
};
use crate::step_up::StepUp;
use crate::step_up::doubles::step_up;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The outbox: keeps the messages, or refuses them.
#[derive(Debug, Default)]
pub(crate) struct RecordedEvents {
    pub(crate) messages: Mutex<Vec<OutboxMessage>>,
    pub(crate) failing: bool,
}

#[async_trait]
impl SocialEventSink for RecordedEvents {
    async fn append(&self, message: OutboxMessage) -> Result<(), EventsFailed> {
        if self.failing {
            return Err(EventsFailed);
        }
        locked(&self.messages).push(message);
        Ok(())
    }
}

impl RecordedEvents {
    /// The types of the stored events.
    pub(crate) fn types(&self) -> Vec<String> {
        locked(&self.messages)
            .iter()
            .map(|message| message.event_type.clone())
            .collect()
    }
}

/// The provider account that the callback of the tests resolves to.
pub(crate) const PROVIDER_ID: &str = "gh-1";

/// The start of the link of `provider` with the second-factor `code`.
pub(crate) fn starting(provider: &str, code: Option<&str>) -> StartSocialLink {
    StartSocialLink {
        provider: provider.to_owned(),
        redirect_uri: "https://api.test/cb".to_owned(),
        two_factor_code: code.map(str::to_owned),
        client_address: CLIENT.to_owned(),
    }
}

/// What the callback of `provider` brings to a link, with the code of the flow of the tests.
pub(crate) fn completing(provider: &str, code_verifier: &str) -> CompleteSocialLink {
    CompleteSocialLink {
        provider: provider.to_owned(),
        code: "code-1".to_owned(),
        code_verifier: code_verifier.to_owned(),
        client_address: CLIENT.to_owned(),
    }
}

/// The publisher over `sink`, for [`TOPIC`].
pub(crate) fn events(sink: Arc<RecordedEvents>) -> SocialEvents {
    SocialEvents::new(
        sink,
        TOPIC.to_owned(),
        Arc::new(FakeClock::at(now())),
        Arc::new(SequenceUuidGenerator::starting_at(900)),
    )
}

/// The doubles that a link handler is assembled from.
pub(crate) struct Wiring {
    pub(crate) flows: Arc<Flows>,
    pub(crate) providers: SocialProviders,
    pub(crate) identities: Arc<MemoryIdentities>,
    pub(crate) users: Arc<InMemoryUsers>,
    pub(crate) session: FoundSession,
    pub(crate) step_up: StepUp,
    pub(crate) sink: Arc<RecordedEvents>,
    pub(crate) audit: Arc<RecordedAudit>,
}

/// The handler over the doubles of a test.
pub(crate) fn handler(wiring: Wiring) -> SocialLinkHandler {
    SocialLinkHandler::new(SocialLinkPorts {
        audit: wiring.audit,
        flows: wiring.flows,
        providers: wiring.providers,
        identities: Arc::<MemoryIdentities>::clone(&wiring.identities),
        unlinks: wiring.identities,
        users: wiring.users,
        sessions: Arc::new(wiring.session),
        step_up: wiring.step_up,
        events: events(wiring.sink),
        clock: Arc::new(FakeClock::at(now())),
        ids: Arc::new(SequenceUuidGenerator::starting_at(700)),
    })
}

/// Everything a test looks at.
pub(crate) struct Rig {
    pub(crate) handler: SocialLinkHandler,
    pub(crate) flows: Arc<Flows>,
    pub(crate) provider: Arc<ScriptedProvider>,
    pub(crate) identities: Arc<MemoryIdentities>,
    pub(crate) events: Arc<RecordedEvents>,
    pub(crate) audit: Arc<RecordedAudit>,
}

/// The parts of a rig that a test replaces.
pub(crate) struct Parts {
    pub(crate) flows: Flows,
    pub(crate) profile: Result<SocialProfile, SocialFlowError>,
    pub(crate) exchange: Result<(), SocialFlowError>,
    pub(crate) identities: MemoryIdentities,
    pub(crate) users: InMemoryUsers,
    pub(crate) session: FoundSession,
    pub(crate) step_up: StepUp,
    pub(crate) events: RecordedEvents,
}

impl Parts {
    /// A github link of a user without two-factor authentication, who signed in 10 s ago.
    pub(crate) fn github() -> Self {
        Self {
            flows: Flows::of(SocialProvider::Github, true),
            profile: Ok(profile(PROVIDER_ID, "link@example.com", true)),
            exchange: Ok(()),
            identities: MemoryIdentities::default(),
            users: InMemoryUsers::new().with(user_record(false, None)),
            session: FoundSession {
                session: Some(session_aged(Duration::from_secs(10))),
                failing: false,
            },
            step_up: step_up(Some(Duration::from_secs(10)), MemoryStore::default(), false),
            events: RecordedEvents::default(),
        }
    }

    /// The same, for a user with two-factor authentication.
    pub(crate) fn with_two_factor(mut self) -> Self {
        self.users = InMemoryUsers::new().with(user_record(true, Some(ENCRYPTED)));
        self
    }

    pub(crate) fn rig(self) -> Rig {
        let flows = Arc::new(self.flows);
        let provider = Arc::new(ScriptedProvider {
            provider: SocialProvider::Github,
            profile: self.profile,
            exchange: self.exchange,
            exchanged: Mutex::new(Vec::new()),
        });
        let identities = Arc::new(self.identities);
        let events = Arc::new(self.events);
        let client: Arc<dyn SocialProviderClient> = Arc::<ScriptedProvider>::clone(&provider);
        let audit = Arc::new(RecordedAudit::default());
        let handler = handler(Wiring {
            audit: Arc::<RecordedAudit>::clone(&audit),
            flows: Arc::<Flows>::clone(&flows),
            providers: SocialProviders::new(vec![client]),
            identities: Arc::<MemoryIdentities>::clone(&identities),
            users: Arc::new(self.users),
            session: self.session,
            step_up: self.step_up,
            sink: Arc::<RecordedEvents>::clone(&events),
        });
        Rig {
            handler,
            flows,
            provider,
            identities,
            events,
            audit,
        }
    }
}
