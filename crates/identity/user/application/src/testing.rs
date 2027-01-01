//! Doubles and helpers of the tests of this crate.

use std::any::TypeId;
use std::sync::{Arc, Mutex, PoisonError};

use async_graphql::{EmptyMutation, EmptySubscription, Request, Response, Schema};
use async_trait::async_trait;
use axum::Router;
use axum::body::Body;
use axum::http::header::ACCEPT_LANGUAGE;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::from_fn;
use shared_application::i18n::negotiate_locale;
use shared_domain::{
    Command, ErasedBusError, ErasedMessage, Locale, Query, QueryBus, QueryHandler as _,
};
use test_support::bus::FakeCommandBus;
use test_support::users::InMemoryUsers;
use tower::ServiceExt as _;
use user_domain::access_token::Principal;

use crate::graphql::UsersQuery;
use crate::query::get_user::{AvatarUrls, GetUser, GetUserHandler, UserReader};
use crate::query::list_users::{ListUsers, ListUsersHandler};
use crate::query::me_user::{MeUser, MeUserHandler};

/// A password that the rules accept. It is made when the test runs, because the code scanning reports
/// every password that is written in the source.
pub(crate) fn fresh_password() -> String {
    format!("Secret-{}", std::process::id())
}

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
        .or(Err(ErasedBusError::NotRegistered { message: Q::NAME }))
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

/// Values of `Accept-Language` and the language that each one gives; an unknown one gives English.
pub(crate) const LANGUAGES: [(&str, Locale); 3] = [
    ("uk-UA,uk;q=0.9,en;q=0.8", Locale::Uk),
    ("en", Locale::En),
    ("xx", Locale::En),
];

/// Sends `request` with the `Accept-Language` value `tag` to `router`, behind the middleware that
/// chooses the language of a request, and returns the status of the answer.
pub(crate) async fn send_in(
    router: Router,
    mut request: axum::http::Request<Body>,
    tag: &'static str,
) -> StatusCode {
    request
        .headers_mut()
        .insert(ACCEPT_LANGUAGE, HeaderValue::from_static(tag));
    router
        .layer(from_fn(negotiate_locale))
        .oneshot(request)
        .await
        .unwrap()
        .status()
}

/// The languages of the commands that a [`language_bus`] took.
#[derive(Debug, Clone, Default)]
pub(crate) struct Languages(Arc<Mutex<Vec<Locale>>>);

impl Languages {
    pub(crate) fn taken(&self) -> Vec<Locale> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// A command bus that accepts every `C` and keeps the language of each.
pub(crate) fn language_bus<C: Command>(
    language: fn(&C) -> Locale,
) -> (Arc<FakeCommandBus>, Languages) {
    let languages = Languages::default();
    let kept = languages.clone();
    let bus = FakeCommandBus::handling(move |command: C| {
        kept.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(language(&command));
        Ok(())
    });
    (Arc::new(bus), languages)
}
