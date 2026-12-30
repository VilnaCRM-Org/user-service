//! Shared kernel, domain layer: the aggregate and event abstractions, the command, query and event
//! bus ports, the technical ports (cache, clock, UUID generator), the e-mail value object and the value objects that every
//! bounded context uses.
//!
//! This crate is framework-free: it depends on other domain crates and on the few third-party crates
//! that `architecture.toml` lists for the domain layer, and on nothing else.

pub mod aggregate;
pub mod audit;
pub mod breaker;
pub mod bus;
pub mod clock;
pub mod email;
pub mod error;
pub mod event;
pub mod i18n;
pub mod id;
pub mod metrics;
pub mod port;
pub mod value_object;

pub use aggregate::{AggregateRoot, RecordedEvents};
pub use audit::{AuditEvent, AuditKind, AuditLog, AuditSubject, NoAudit};
pub use bus::command::{Command, CommandBus, CommandHandler};
pub use bus::error::{BusError, ErasedBusError, ErasedMessage};
pub use bus::event::{EventBus, EventBusError, SubscriberFailure};
pub use bus::query::{Query, QueryBus, QueryHandler};
pub use clock::Clock;
pub use email::{InvalidEmail, NormalizedEmail};
pub use error::{BoxError, Classified, ErrorClass, error_chain};
pub use event::{DomainEvent, DomainEventSubscriber, EventMetadata};
pub use i18n::{Arg, Domain, Locale, Translator};
pub use id::UuidGenerator;
pub use metrics::{Counter, Gauge, Histogram, Label, Metrics, NoMetrics};
pub use port::cache::{Cache, CacheError};
pub use value_object::page_request::{InvalidPageRequest, PageRequest};
pub use value_object::uuid::{InvalidUuid, Uuid};
