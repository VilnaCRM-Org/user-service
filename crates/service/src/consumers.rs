//! The subscribers of `user.events.v1` and the registry that `service consume` is built with.
//!
//! The consumer calls one handler per event type, and the log of the processed messages makes a
//! second delivery of an `(event_id, event_type)` a no-op. Several subscribers of one event type
//! run as one handler ([`FanOut`]); each is counted under its own name when it fails, and a retry
//! of the message runs them all again, so every subscriber gives the same result the second time.

use std::collections::BTreeMap;
use std::sync::Arc;

use shared_application::consumer::{
    ConsumedMessage, HandlerError, HandlerRegistry, MessageHandler,
};
use shared_domain::Metrics;
use shared_domain::port::storage::ObjectStore;
use user_application::subscriber::account_notifications::{
    self, AccountNotificationSettings, AccountNotifications,
};
use user_application::subscriber::avatar_cleanup::{self, AvatarCleanup};
use user_application::subscriber::mail_records_cleanup::{self, MailRecordsCleanup};
use user_application::subscriber::metrics::{self, BusinessMetric, COUNTED, FailureCounted};
use user_domain::mail_records::MailRecords;
use user_domain::notification::NotificationQueue;

/// What the subscribers act on.
#[derive(Debug, Clone)]
pub struct SubscriberPorts {
    /// Keeps the avatar images.
    pub store: Arc<dyn ObjectStore>,
    /// The mail records of the users.
    pub mail_records: Arc<dyn MailRecords>,
    /// Where the business metrics and the failures of the subscribers are counted.
    pub metrics: Arc<dyn Metrics>,
    /// Where the account notifications are queued for notification-service.
    pub notifications: Arc<dyn NotificationQueue>,
    /// Whether and where the account notifications are queued.
    pub account_notifications: AccountNotificationSettings,
}

/// Runs every handler of one event type, in the order they were registered.
///
/// A failure of one does not stop the others. When several fail, a transient failure wins over a
/// permanent one, because another attempt can still help the subscriber that failed transiently.
#[derive(Debug)]
pub struct FanOut {
    handlers: Vec<Arc<dyn MessageHandler>>,
    counters: Vec<Arc<dyn MessageHandler>>,
}

impl FanOut {
    /// The handler that runs `handlers`.
    #[must_use]
    pub fn new(handlers: Vec<Arc<dyn MessageHandler>>) -> Self {
        Self {
            handlers,
            counters: Vec::new(),
        }
    }

    /// Adds the handlers that count the event: they run only when every other handler succeeded, so
    /// a retry of the message, which runs the others again, never counts the event twice.
    #[must_use]
    pub fn counted_by(mut self, counters: Vec<Arc<dyn MessageHandler>>) -> Self {
        self.counters = counters;
        self
    }
}

/// The failure to report when `next` follows `current`.
fn weightier(current: Option<HandlerError>, next: HandlerError) -> HandlerError {
    match current {
        Some(transient @ HandlerError::Transient(_)) => transient,
        _ => next,
    }
}

#[async_trait::async_trait]
impl MessageHandler for FanOut {
    async fn handle(&self, message: &ConsumedMessage) -> Result<(), HandlerError> {
        let mut failure = None;
        for handler in &self.handlers {
            if let Err(error) = handler.handle(message).await {
                failure = Some(weightier(failure, error));
            }
        }
        if let Some(error) = failure {
            return Err(error);
        }
        for counter in &self.counters {
            counter.handle(message).await?;
        }
        Ok(())
    }
}

/// One subscriber and the event type it is registered for.
struct Registration {
    event_type: &'static str,
    handler: Arc<dyn MessageHandler>,
    counts: bool,
}

/// The subscribers of this service. The stories that own another one add its line here.
fn registrations(ports: &SubscriberPorts) -> Vec<Registration> {
    let counted = |name, handler: Arc<dyn MessageHandler>| -> Arc<dyn MessageHandler> {
        Arc::new(FailureCounted::new(
            name,
            handler,
            Arc::clone(&ports.metrics),
        ))
    };
    let mut all = vec![
        Registration {
            event_type: AvatarCleanup::event_type(),
            handler: counted(
                avatar_cleanup::SUBSCRIBER,
                Arc::new(AvatarCleanup::new(Arc::clone(&ports.store))),
            ),
            counts: false,
        },
        Registration {
            event_type: MailRecordsCleanup::event_type(),
            handler: counted(
                mail_records_cleanup::SUBSCRIBER,
                Arc::new(MailRecordsCleanup::new(Arc::clone(&ports.mail_records))),
            ),
            counts: false,
        },
    ];
    let notifications: Arc<dyn MessageHandler> = counted(
        account_notifications::SUBSCRIBER,
        Arc::new(AccountNotifications::new(
            Arc::clone(&ports.notifications),
            ports.account_notifications.clone(),
        )),
    );
    all.extend(
        account_notifications::EVENT_TYPES
            .iter()
            .map(|event_type| Registration {
                event_type,
                handler: Arc::clone(&notifications),
                counts: false,
            }),
    );
    all.extend(COUNTED.iter().map(|(event_type, counter)| Registration {
        event_type,
        handler: counted(
            metrics::SUBSCRIBER,
            Arc::new(BusinessMetric::new(Arc::clone(&ports.metrics), *counter)),
        ),
        counts: true,
    }));
    all
}

/// The handlers of the consumer, one registration per event type.
#[must_use]
pub fn registry(ports: &SubscriberPorts) -> HandlerRegistry {
    type Handlers = (Vec<Arc<dyn MessageHandler>>, Vec<Arc<dyn MessageHandler>>);
    let mut by_type: BTreeMap<&str, Handlers> = BTreeMap::new();
    for registration in registrations(ports) {
        let (actions, counters) = by_type.entry(registration.event_type).or_default();
        if registration.counts {
            counters.push(registration.handler);
        } else {
            actions.push(registration.handler);
        }
    }
    by_type.into_iter().fold(
        HandlerRegistry::new(),
        |registry, (event_type, (actions, counters))| {
            registry.with(
                event_type,
                Arc::new(FanOut::new(actions).counted_by(counters)),
            )
        },
    )
}

#[cfg(test)]
mod tests;
