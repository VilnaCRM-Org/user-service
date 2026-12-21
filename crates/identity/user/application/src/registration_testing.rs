//! Doubles of the buses and the state of the registration tests.

use std::any::TypeId;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use axum::extract::FromRef;
use shared_domain::{CommandBus, ErasedBusError, ErasedMessage, QueryBus, UuidGenerator};
use test_support::id::SequenceUuidGenerator;
use user_domain::user::UserRepositoryError;

use crate::command::create_user::{CreateUser, CreateUserError};
use crate::error::UserReadError;
use crate::query::email_taken::EmailTaken;

/// A query bus that answers `EmailTaken` and a command bus that takes `CreateUser`.
#[derive(Debug)]
pub(crate) struct Buses {
    taken: Result<bool, UserReadError>,
    refusal: Mutex<Option<CreateUserError>>,
    pub(crate) dispatched: Mutex<Vec<CreateUser>>,
    pub(crate) asked: Mutex<Vec<String>>,
}

impl Buses {
    /// Buses that find the address free (`taken` false) or taken, and accept every command.
    pub(crate) fn new(taken: bool) -> Arc<Self> {
        Arc::new(Self {
            taken: Ok(taken),
            refusal: Mutex::default(),
            dispatched: Mutex::default(),
            asked: Mutex::default(),
        })
    }

    /// Buses whose lookup of the address fails.
    pub(crate) fn lookup_failing() -> Arc<Self> {
        Arc::new(Self {
            taken: Err(UserReadError::Unavailable(UserRepositoryError::Unavailable)),
            refusal: Mutex::default(),
            dispatched: Mutex::default(),
            asked: Mutex::default(),
        })
    }

    /// Buses whose command handler fails with `error`.
    pub(crate) fn refusing(error: CreateUserError) -> Arc<Self> {
        let buses = Self::new(false);
        *buses.refusal.lock().unwrap_or_else(PoisonError::into_inner) = Some(error);
        buses
    }
}

#[async_trait]
impl QueryBus for Buses {
    async fn ask_erased(
        &self,
        query_type: TypeId,
        name: &'static str,
        query: ErasedMessage,
    ) -> Result<ErasedMessage, ErasedBusError> {
        let Ok(query) = query.downcast::<EmailTaken>() else {
            return Err(ErasedBusError::NotRegistered { message: name });
        };
        assert_eq!(query_type, TypeId::of::<EmailTaken>());
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(query.email);
        match &self.taken {
            Ok(taken) => Ok(Box::new(*taken)),
            Err(error) => Err(ErasedBusError::Handler(Box::new(error.clone()))),
        }
    }
}

#[async_trait]
impl CommandBus for Buses {
    async fn dispatch_erased(
        &self,
        command_type: TypeId,
        name: &'static str,
        command: ErasedMessage,
    ) -> Result<(), ErasedBusError> {
        let Ok(command) = command.downcast::<CreateUser>() else {
            return Err(ErasedBusError::NotRegistered { message: name });
        };
        assert_eq!(command_type, TypeId::of::<CreateUser>());
        self.dispatched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(*command);
        let refusal = self
            .refusal
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        refusal.map_or(Ok(()), |error| {
            Err(ErasedBusError::Handler(Box::new(error)))
        })
    }
}

/// The state of a router that serves the registration.
#[derive(Debug, Clone, FromRef)]
pub(crate) struct RegistrationState {
    pub(crate) queries: Arc<dyn QueryBus>,
    pub(crate) commands: Arc<dyn CommandBus>,
    pub(crate) ids: Arc<dyn UuidGenerator>,
}

impl RegistrationState {
    /// The state over `buses`, with identifiers from 1 on.
    pub(crate) fn over(buses: &Arc<Buses>) -> Self {
        Self {
            queries: Arc::<Buses>::clone(buses),
            commands: Arc::<Buses>::clone(buses),
            ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        }
    }
}
