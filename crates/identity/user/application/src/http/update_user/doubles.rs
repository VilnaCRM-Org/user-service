//! Doubles of the buses and the state of the update tests.

use std::any::TypeId;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use axum::extract::FromRef;
use shared_domain::{CommandBus, ErasedBusError, ErasedMessage, QueryBus};

use crate::command::update_user::{UpdateUser, UpdateUserError};
use crate::error::UserReadError;
use crate::query::email_taken_by_other::EmailTakenByOther;
use crate::query::get_user::{GetUser, UserView};

pub(crate) const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

/// The account as it is read.
pub(crate) fn view() -> UserView {
    UserView {
        id: OWNER.to_owned(),
        email: "owner@example.com".to_owned(),
        initials: "OW".to_owned(),
        confirmed: true,
        has_password: true,
        pending_email: None,
        two_factor_enabled: Some(false),
        avatar_url: None,
    }
}

/// Buses that read one account, answer the lookup of the address and take `UpdateUser`.
#[derive(Debug)]
pub(crate) struct Buses {
    pub(crate) read: Result<UserView, UserReadError>,
    pub(crate) taken: Result<bool, UserReadError>,
    pub(crate) refusal: fn() -> Option<UpdateUserError>,
    pub(crate) dispatched: Mutex<Vec<UpdateUser>>,
    pub(crate) asked: Mutex<Vec<&'static str>>,
}

impl Buses {
    /// Buses that accept every update.
    pub(crate) fn new() -> Self {
        Self {
            read: Ok(view()),
            taken: Ok(false),
            refusal: || None,
            dispatched: Mutex::default(),
            asked: Mutex::default(),
        }
    }

    pub(crate) fn dispatched(&self) -> Vec<UpdateUser> {
        self.dispatched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn asked(&self) -> Vec<&'static str> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl QueryBus for Buses {
    async fn ask_erased(
        &self,
        _query_type: TypeId,
        name: &'static str,
        query: ErasedMessage,
    ) -> Result<ErasedMessage, ErasedBusError> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(name);
        let query = match query.downcast::<GetUser>() {
            Ok(_get) => {
                return match &self.read {
                    Ok(view) => Ok(Box::new(view.clone())),
                    Err(error) => Err(ErasedBusError::Handler(Box::new(error.clone()))),
                };
            }
            Err(other) => other,
        };
        match query.downcast::<EmailTakenByOther>() {
            Ok(_taken) => match &self.taken {
                Ok(taken) => Ok(Box::new(*taken)),
                Err(error) => Err(ErasedBusError::Handler(Box::new(error.clone()))),
            },
            Err(_other) => Err(ErasedBusError::NotRegistered { message: name }),
        }
    }
}

#[async_trait]
impl CommandBus for Buses {
    async fn dispatch_erased(
        &self,
        _command_type: TypeId,
        name: &'static str,
        command: ErasedMessage,
    ) -> Result<(), ErasedBusError> {
        let Ok(command) = command.downcast::<UpdateUser>() else {
            return Err(ErasedBusError::NotRegistered { message: name });
        };
        self.dispatched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(*command);
        (self.refusal)().map_or(Ok(()), |error| {
            Err(ErasedBusError::Handler(Box::new(error)))
        })
    }
}

/// The state of a router that serves the update.
#[derive(Debug, Clone, FromRef)]
pub(crate) struct UpdateState {
    pub(crate) queries: Arc<dyn QueryBus>,
    pub(crate) commands: Arc<dyn CommandBus>,
}

impl UpdateState {
    pub(crate) fn over(buses: &Arc<Buses>) -> Self {
        Self {
            queries: Arc::<Buses>::clone(buses),
            commands: Arc::<Buses>::clone(buses),
        }
    }
}
