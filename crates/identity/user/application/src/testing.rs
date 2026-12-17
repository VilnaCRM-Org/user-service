//! Doubles and helpers of the tests of this crate.

use std::any::TypeId;
use std::sync::Arc;

use async_graphql::{EmptyMutation, EmptySubscription, Request, Response, Schema};
use async_trait::async_trait;
use shared_domain::{ErasedBusError, ErasedMessage, Query, QueryBus, QueryHandler as _};
use test_support::users::InMemoryUsers;
use user_domain::access_token::Principal;

use crate::graphql::UsersQuery;
use crate::query::get_user::{AvatarUrls, GetUser, GetUserHandler, UserReader};
use crate::query::list_users::{ListUsers, ListUsersHandler};
use crate::query::me_user::{MeUser, MeUserHandler};

/// A query bus over the real handlers of the three reads.
#[derive(Debug)]
pub(crate) struct ReadBus {
    reader: UserReader,
}

impl ReadBus {
    /// The bus over `users`.
    pub(crate) fn new(users: InMemoryUsers) -> Self {
        Self {
            reader: UserReader::new(
                Arc::new(users),
                AvatarUrls::new("https://cdn.example.com", ""),
            ),
        }
    }
}

fn erased<O: Send + 'static, E: std::error::Error + Send + 'static>(
    result: Result<O, E>,
) -> Result<ErasedMessage, ErasedBusError> {
    match result {
        Ok(output) => Ok(Box::new(output)),
        Err(error) => Err(ErasedBusError::Handler(Box::new(error))),
    }
}

fn typed<Q: Query>(query: ErasedMessage) -> Result<Q, ErasedBusError> {
    query
        .downcast::<Q>()
        .map(|query| *query)
        .map_err(|_other| ErasedBusError::NotRegistered { message: Q::NAME })
}

#[async_trait]
impl QueryBus for ReadBus {
    async fn ask_erased(
        &self,
        query_type: TypeId,
        name: &'static str,
        query: ErasedMessage,
    ) -> Result<ErasedMessage, ErasedBusError> {
        if query_type == TypeId::of::<GetUser>() {
            let handler = GetUserHandler::new(self.reader.clone());
            erased(handler.handle(typed::<GetUser>(query)?).await)
        } else if query_type == TypeId::of::<ListUsers>() {
            let handler = ListUsersHandler::new(self.reader.clone());
            erased(handler.handle(typed::<ListUsers>(query)?).await)
        } else if query_type == TypeId::of::<MeUser>() {
            let handler = MeUserHandler::new(self.reader.clone());
            erased(handler.handle(typed::<MeUser>(query)?).await)
        } else {
            Err(ErasedBusError::NotRegistered { message: name })
        }
    }
}

/// The type of the schema of the user reads.
pub(crate) type ReadSchema = Schema<UsersQuery, EmptyMutation, EmptySubscription>;

/// The schema of the user reads over `users`.
pub(crate) fn schema(users: InMemoryUsers) -> ReadSchema {
    let bus: Arc<dyn QueryBus> = Arc::new(ReadBus::new(users));
    Schema::build(UsersQuery::default(), EmptyMutation, EmptySubscription)
        .data(bus)
        .finish()
}

/// Runs `query` as `caller`.
pub(crate) async fn run(schema: &ReadSchema, query: &str, caller: Option<Principal>) -> Response {
    let request = Request::new(query);
    let request = match caller {
        Some(principal) => request.data(principal),
        None => request,
    };
    schema.execute(request).await
}

/// The principal of the signed-in user `subject`.
pub(crate) fn signed_in(subject: &str) -> Principal {
    Principal::new(
        subject.to_owned(),
        None,
        vec![user_domain::access_token::ROLE_USER.to_owned()],
    )
}
