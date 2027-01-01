//! Doubles of the ports of the social sign-in, and a handler assembled from them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::session::ClientContext;
use user_domain::social::{
    FlowRequest, FlowState, LinkGuard, SocialFlowError, SocialFlows, SocialIdentity,
    SocialIdentityError, SocialIdentityRepository, SocialProfile, SocialProvider,
    SocialProviderClient, SocialProviders, SocialUnlinkRepository, StartedFlow,
    UnlinkedSocialIdentity,
};
use user_domain::user::UserRecord;

use super::{SocialCallback, SocialSignInHandler, SocialSignInPorts};
use crate::command::sign_in::SessionPorts;
use crate::command::sign_in::doubles::{
    CountingLockout, FixedIssuer, FixedTokens, MemorySessions, PlainHasher, RecordedAudit, SETTINGS,
};
use crate::command::social_link::doubles::{RecordedEvents, Wiring, handler as link_handler};
use crate::command::two_factor::doubles::{FoundSession, session_aged};
use crate::step_up::doubles::recent;

/// The identifier of the account that exists in the tests.
pub(crate) const USER_ID: &str = "018dd6ba-e901-7a8c-b27d-65d122caca6b";
/// The address of the account that exists in the tests.
pub(crate) const EMAIL: &str = "known@example.com";
/// The state, the binding token and the code of the tests.
pub(crate) const STATE: &str = "state-1";
pub(crate) const BINDING: &str = "binding-1";
pub(crate) const CODE: &str = "code-1";

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a [`Flows`] refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowFault {
    None,
    Consume(SocialFlowError),
    Start(SocialFlowError),
}

/// The flows: a state `STATE` of `provider` bound to `BINDING`, consumed once.
#[derive(Debug)]
pub(crate) struct Flows {
    pub(crate) state: Mutex<Option<FlowState>>,
    pub(crate) fault: FlowFault,
    pub(crate) started: Mutex<Vec<FlowRequest>>,
    pub(crate) consumed: Mutex<Vec<String>>,
}

impl Flows {
    pub(crate) fn of(provider: SocialProvider, link: bool) -> Self {
        Self {
            state: Mutex::new(Some(FlowState {
                provider,
                code_verifier: "verifier-1".to_owned(),
                flow_binding_hash: BINDING.to_owned(),
                redirect_uri: "https://api.test/cb".to_owned(),
                created_at: SystemTime::UNIX_EPOCH,
                link: link.then(|| user_domain::social::LinkContext {
                    user_id: USER_ID.to_owned(),
                    session_id: "session-1".to_owned(),
                }),
            })),
            fault: FlowFault::None,
            started: Mutex::new(Vec::new()),
            consumed: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl SocialFlows for Flows {
    async fn start(&self, request: &FlowRequest) -> Result<StartedFlow, SocialFlowError> {
        if let FlowFault::Start(error) = self.fault {
            return Err(error);
        }
        locked(&self.started).push(request.clone());
        Ok(StartedFlow {
            authorization_url: format!("https://provider.test/{}", request.provider),
            state: STATE.to_owned(),
            flow_binding_token: BINDING.to_owned(),
        })
    }

    async fn consume(
        &self,
        provider: &str,
        state: &str,
        flow_binding: &str,
    ) -> Result<FlowState, SocialFlowError> {
        if let FlowFault::Consume(error) = self.fault {
            return Err(error);
        }
        locked(&self.consumed).push(format!("{provider}/{state}/{flow_binding}"));
        let flow = locked(&self.state)
            .take()
            .ok_or(SocialFlowError::InvalidState)?;
        if flow.provider.as_str() != provider {
            return Err(SocialFlowError::ProviderMismatch);
        }
        Ok(flow)
    }
}

/// A provider that answers with `profile`, or fails at `fault`.
#[derive(Debug)]
pub(crate) struct ScriptedProvider {
    pub(crate) provider: SocialProvider,
    pub(crate) profile: Result<SocialProfile, SocialFlowError>,
    pub(crate) exchange: Result<(), SocialFlowError>,
    pub(crate) exchanged: Mutex<Vec<(String, String)>>,
}

#[async_trait]
impl SocialProviderClient for ScriptedProvider {
    fn provider(&self) -> SocialProvider {
        self.provider
    }

    fn authorization_url(&self, state: &str, code_challenge: &str) -> String {
        format!("https://provider.test/{state}/{code_challenge}")
    }

    async fn exchange_code(
        &self,
        code: &str,
        code_verifier: &str,
    ) -> Result<String, SocialFlowError> {
        locked(&self.exchanged).push((code.to_owned(), code_verifier.to_owned()));
        self.exchange.map(|()| "access".to_owned())
    }

    async fn fetch_profile(&self, _access_token: &str) -> Result<SocialProfile, SocialFlowError> {
        self.profile.clone()
    }

    async fn fetch_provider_id(&self, _access_token: &str) -> Result<String, SocialFlowError> {
        self.profile.clone().map(|profile| profile.provider_id)
    }
}

/// A change that reaches the store before the request writes to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Overtaken {
    /// The account changes before a guarded link.
    Account,
    /// The link is removed before its use is recorded.
    LinkRemoved,
}

/// The links and the records of unlinks in memory.
#[derive(Debug, Default)]
pub(crate) struct MemoryIdentities {
    pub(crate) identities: Mutex<Vec<SocialIdentity>>,
    pub(crate) unlinks: Mutex<Vec<UnlinkedSocialIdentity>>,
    pub(crate) failing: bool,
    pub(crate) insert_refused: Option<SocialIdentityError>,
    /// What happens to the account or the link while a request runs.
    pub(crate) overtaken: Option<Overtaken>,
}

impl MemoryIdentities {
    fn check(&self) -> Result<(), SocialIdentityError> {
        if self.failing {
            Err(SocialIdentityError::Unavailable)
        } else {
            Ok(())
        }
    }

    /// Stores `identity`, unless the store is set to refuse it.
    pub(crate) fn insert(&self, identity: &SocialIdentity) -> Result<(), SocialIdentityError> {
        self.check()?;
        if let Some(error) = self.insert_refused {
            return Err(error);
        }
        locked(&self.identities).push(identity.clone());
        Ok(())
    }
}

#[async_trait]
impl SocialIdentityRepository for MemoryIdentities {
    async fn link_if_unchanged(
        &self,
        identity: &SocialIdentity,
        forgotten: Option<&UnlinkedSocialIdentity>,
        _guard: LinkGuard<'_>,
    ) -> Result<bool, SocialIdentityError> {
        if self.overtaken == Some(Overtaken::Account) {
            return Ok(false);
        }
        self.insert(identity)?;
        if let Some(record) = forgotten {
            locked(&self.unlinks).retain(|r| r.id != record.id);
        }
        Ok(true)
    }

    async fn touch_last_used(&self, id: &str, at: SystemTime) -> Result<bool, SocialIdentityError> {
        self.check()?;
        if self.overtaken == Some(Overtaken::LinkRemoved) {
            return Ok(false);
        }
        let mut touched = false;
        for identity in locked(&self.identities).iter_mut().filter(|i| i.id == id) {
            identity.touch_last_used(at);
            touched = true;
        }
        Ok(touched)
    }

    async fn find_by_account(
        &self,
        provider: SocialProvider,
        provider_id: &str,
    ) -> Result<Option<SocialIdentity>, SocialIdentityError> {
        self.check()?;
        Ok(locked(&self.identities)
            .iter()
            .find(|i| i.provider == provider && i.provider_id == provider_id)
            .cloned())
    }

    async fn find_by_user_and_provider(
        &self,
        user_id: &str,
        provider: SocialProvider,
    ) -> Result<Option<SocialIdentity>, SocialIdentityError> {
        self.check()?;
        Ok(locked(&self.identities)
            .iter()
            .find(|i| i.provider == provider && i.user_id == user_id)
            .cloned())
    }

    async fn find_by_user(
        &self,
        user_id: &str,
    ) -> Result<Vec<SocialIdentity>, SocialIdentityError> {
        self.check()?;
        Ok(locked(&self.identities)
            .iter()
            .filter(|i| i.user_id == user_id)
            .cloned()
            .collect())
    }

    async fn delete(&self, identity: &SocialIdentity) -> Result<(), SocialIdentityError> {
        self.check()?;
        locked(&self.identities).retain(|i| i.id != identity.id);
        Ok(())
    }

    async fn remove_and_record_unlink(
        &self,
        identity: &SocialIdentity,
        record: &UnlinkedSocialIdentity,
    ) -> Result<(), SocialIdentityError> {
        SocialIdentityRepository::delete(self, identity).await?;
        locked(&self.unlinks).push(record.clone());
        Ok(())
    }
}

#[async_trait]
impl SocialUnlinkRepository for MemoryIdentities {
    async fn save(&self, record: &UnlinkedSocialIdentity) -> Result<(), SocialIdentityError> {
        self.check()?;
        locked(&self.unlinks).push(record.clone());
        Ok(())
    }

    async fn find(
        &self,
        user_id: &str,
        provider: SocialProvider,
        provider_id: &str,
    ) -> Result<Option<UnlinkedSocialIdentity>, SocialIdentityError> {
        self.check()?;
        Ok(locked(&self.unlinks)
            .iter()
            .find(|r| {
                r.user_id == user_id && r.provider == provider && r.provider_id == provider_id
            })
            .cloned())
    }

    async fn delete(&self, record: &UnlinkedSocialIdentity) -> Result<(), SocialIdentityError> {
        self.check()?;
        locked(&self.unlinks).retain(|r| r.id != record.id);
        Ok(())
    }
}

/// The profile of `provider_id` with `email`.
pub(crate) fn profile(provider_id: &str, email: &str, verified: bool) -> SocialProfile {
    SocialProfile {
        provider_id: provider_id.to_owned(),
        email: email.to_owned(),
        name: "Jane Doe".to_owned(),
        email_verified: verified,
    }
}

/// The account that exists in the tests: confirmed, without two-factor authentication.
pub(crate) fn known_user() -> UserRecord {
    record(USER_ID, EMAIL)
}

/// Everything a test looks at after a callback.
pub(crate) struct Rig {
    pub(crate) handler: SocialSignInHandler,
    pub(crate) flows: Arc<Flows>,
    pub(crate) provider: Arc<ScriptedProvider>,
    pub(crate) identities: Arc<MemoryIdentities>,
    pub(crate) users: Arc<InMemoryUsers>,
    pub(crate) sessions: Arc<MemorySessions>,
    pub(crate) audit: Arc<RecordedAudit>,
}

/// The parts of a rig that a test replaces.
pub(crate) struct Parts {
    pub(crate) flows: Flows,
    pub(crate) profile: Result<SocialProfile, SocialFlowError>,
    pub(crate) exchange: Result<(), SocialFlowError>,
    pub(crate) identities: MemoryIdentities,
    pub(crate) users: InMemoryUsers,
    pub(crate) sessions: MemorySessions,
    pub(crate) hasher: PlainHasher,
    pub(crate) lockout: CountingLockout,
}

impl Parts {
    /// A github sign-in with `profile`.
    pub(crate) fn github(profile: SocialProfile) -> Self {
        Self {
            flows: Flows::of(SocialProvider::Github, false),
            profile: Ok(profile),
            exchange: Ok(()),
            identities: MemoryIdentities::default(),
            users: InMemoryUsers::new(),
            sessions: MemorySessions::default(),
            hasher: PlainHasher { failing: false },
            lockout: CountingLockout::new(3),
        }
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
        let users = Arc::new(self.users);
        let sessions = Arc::new(self.sessions);
        let audit = Arc::new(RecordedAudit::default());
        let lockout = Arc::new(self.lockout);
        let clock = Arc::new(FakeClock::at(
            SystemTime::UNIX_EPOCH
                .checked_add(Duration::from_secs(1_000))
                .unwrap(),
        ));
        let client: Arc<dyn SocialProviderClient> = Arc::<ScriptedProvider>::clone(&provider);
        let link = link_handler(Wiring {
            audit: Arc::<RecordedAudit>::clone(&audit),
            flows: Arc::<Flows>::clone(&flows),
            providers: SocialProviders::new(vec![Arc::clone(&client)]),
            identities: Arc::<MemoryIdentities>::clone(&identities),
            users: Arc::<InMemoryUsers>::clone(&users),
            session: FoundSession {
                session: Some(session_aged(Duration::from_secs(10))),
                failing: false,
            },
            step_up: recent(),
            sink: Arc::new(RecordedEvents::default()),
        });
        let handler = SocialSignInHandler::new(
            SocialSignInPorts {
                flows: Arc::<Flows>::clone(&flows),
                providers: SocialProviders::new(vec![client]),
                identities: Arc::<MemoryIdentities>::clone(&identities),
                unlinks: Arc::<MemoryIdentities>::clone(&identities),
                users: Arc::<InMemoryUsers>::clone(&users),
                hasher: Arc::new(self.hasher),
                tokens: Arc::new(FixedTokens),
                clock: Arc::<FakeClock>::clone(&clock),
                ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
                lockout,
            },
            SessionPorts {
                sessions: Arc::<MemorySessions>::clone(&sessions),
                access_tokens: Arc::new(FixedIssuer { failing: false }),
                tokens: Arc::new(FixedTokens),
                hashes: Arc::new(FixedTokens),
                clock,
                ids: Arc::new(SequenceUuidGenerator::starting_at(100)),
            },
            SETTINGS,
            Arc::<RecordedAudit>::clone(&audit),
            Arc::new(link),
        );
        Rig {
            handler,
            flows,
            provider,
            identities,
            users,
            sessions,
            audit,
        }
    }
}

/// The callback of the tests for `provider`.
pub(crate) fn callback(provider: &str) -> SocialCallback {
    SocialCallback {
        provider: provider.to_owned(),
        code: CODE.to_owned(),
        state: STATE.to_owned(),
        flow_binding: BINDING.to_owned(),
        client: ClientContext {
            ip_address: "203.0.113.7".to_owned(),
            user_agent: "tests".to_owned(),
        },
    }
}
