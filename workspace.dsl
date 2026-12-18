workspace "Service architecture" "C4 model of the service: system context, containers and components." {
    !identifiers hierarchical
    model {
        properties {
            "structurizr.groupSeparator" "/"
        }
        apiClient = person "API client" "A person or program that calls the REST and GraphQL API."
        system = softwareSystem "Service" "A VilnaCRM service built from the Rust service template." {
            database = container "Database" "Stores the data of every bounded context." "PostgreSQL 16" {
                tags "Database"
            }
            service = container "Service binary" "Serves REST under /api, GraphQL at /api/graphql, /api/health and /ping; also runs migrations and exports the API contracts." "Rust, axum, tokio" {
                compositionRoot = component "service" "Composition root: CLI, configuration, wiring, router, middleware, OpenAPI document, GraphQL schema." "Rust crate"
                group "Shared" {
                    group "Shared/Domain" {
                        sharedDomain = component "shared-domain" "Aggregate root, domain event, bus ports, technical ports, UUID and page value objects." "Rust crate" {
                            tags "Domain"
                        }
                    }
                    group "Shared/Application" {
                        sharedApplication = component "shared-application" "Problem document, problem-aware extractors, fallbacks, request timeout, GraphQL error helpers." "Rust crate" {
                            tags "Application"
                        }
                    }
                    group "Shared/Infrastructure" {
                        sharedInfrastructure = component "shared-infrastructure" "In-process buses, cache adapter, clock, UUID generator, connection pool, migrator." "Rust crate" {
                            tags "Infrastructure"
                        }
                    }
                }
                group "Internal/HealthCheck" {
                    group "Internal/HealthCheck/Domain" {
                        healthCheckDomain = component "health-check-domain" "HealthProbe port, Dependency and HealthReport value objects." "Rust crate" {
                            tags "Domain"
                        }
                    }
                    group "Internal/HealthCheck/Application" {
                        healthCheckApplication = component "health-check-application" "HealthService and the GET /api/health handler." "Rust crate" {
                            tags "Application"
                        }
                    }
                    group "Internal/HealthCheck/Infrastructure" {
                        healthCheckInfrastructure = component "health-check-infrastructure" "PostgreSQL and cache probes." "Rust crate" {
                            tags "Infrastructure"
                        }
                    }
                }
                group "Identity/User" {
                    group "Identity/User/Domain" {
                        userDomain = component "user-domain" "User aggregate, credentials, sessions, two-factor and passkey policies, social identities and flows, domain events and the repository ports." "Rust crate" {
                            tags "Domain"
                        }
                    }
                    group "Identity/User/Application" {
                        userApplication = component "user-application" "User commands, queries and event subscribers, REST handlers and GraphQL resolvers." "Rust crate" {
                            tags "Application"
                        }
                    }
                    group "Identity/User/Infrastructure" {
                        userInfrastructure = component "user-infrastructure" "PostgreSQL repositories, the social provider clients and the other persistence adapters of the user context." "Rust crate" {
                            tags "Infrastructure"
                        }
                    }
                }
                group "Identity/OAuth" {
                    group "Identity/OAuth/Domain" {
                        oauthDomain = component "oauth-domain" "OAuth 2 clients, access tokens, authorisation codes, refresh tokens and their ports." "Rust crate" {
                            tags "Domain"
                        }
                    }
                    group "Identity/OAuth/Application" {
                        oauthApplication = component "oauth-application" "OAuth 2 grants, token endpoint handlers and the ResourceOwner port." "Rust crate" {
                            tags "Application"
                        }
                    }
                    group "Identity/OAuth/Infrastructure" {
                        oauthInfrastructure = component "oauth-infrastructure" "PostgreSQL repositories and the persistence adapters of the oauth context." "Rust crate" {
                            tags "Infrastructure"
                        }
                    }
                }
                compositionRoot -> sharedApplication "Uses fallbacks and middleware"
                compositionRoot -> sharedInfrastructure "Builds buses, cache and pool"
                compositionRoot -> healthCheckApplication "Mounts the health route"
                compositionRoot -> healthCheckInfrastructure "Registers the probes"
                compositionRoot -> sharedDomain "Wires the bus, clock and UUID ports"
                compositionRoot -> healthCheckDomain "Collects the probes behind the HealthProbe port"
                sharedApplication -> sharedDomain "Uses bus errors"
                sharedInfrastructure -> sharedDomain "Implements bus, cache, clock and UUID ports"
                healthCheckDomain -> sharedDomain "Uses the shared error type"
                healthCheckApplication -> healthCheckDomain "Runs probes through the HealthProbe port"
                healthCheckApplication -> sharedApplication "Returns problem documents"
                healthCheckApplication -> sharedDomain "Formats the error chain of a failed probe"
                healthCheckInfrastructure -> healthCheckDomain "Implements HealthProbe"
                healthCheckInfrastructure -> sharedDomain "Uses the Cache port"
                healthCheckInfrastructure -> sharedInfrastructure "Reads the pool and its probe settings"
                compositionRoot -> userApplication "Mounts routes and registers handlers"
                compositionRoot -> userInfrastructure "Registers the repositories"
                compositionRoot -> userDomain "Holds the repositories behind their ports"
                userDomain -> sharedDomain "Uses events, identifiers and value objects"
                userApplication -> userDomain "Uses the aggregates and the repository ports"
                userApplication -> sharedDomain "Uses the clock and identifier ports"
                userApplication -> sharedApplication "Uses extractors and problem documents"
                userInfrastructure -> userDomain "Implements the repository ports"
                userInfrastructure -> sharedDomain "Uses shared value objects"
                userInfrastructure -> sharedInfrastructure "Writes a registration through the unit of work, the outbox and the mail intents"
                compositionRoot -> oauthApplication "Mounts routes and registers handlers"
                compositionRoot -> oauthInfrastructure "Registers the repositories"
                compositionRoot -> oauthDomain "Holds the repositories behind their ports"
                oauthDomain -> sharedDomain "Uses events, identifiers and value objects"
                oauthApplication -> oauthDomain "Uses the aggregates and the repository ports"
                oauthApplication -> sharedDomain "Uses the clock and identifier ports"
                oauthApplication -> sharedApplication "Uses extractors and problem documents"
                oauthInfrastructure -> oauthDomain "Implements the repository ports"
                oauthInfrastructure -> sharedDomain "Uses shared value objects"
                oauthInfrastructure -> sharedInfrastructure "Runs the batch loop of the reaper"
                sharedInfrastructure -> database "Opens the connection pool and applies migrations" "SQL over TCP"
                healthCheckInfrastructure -> database "Runs SELECT 1" "SQL over TCP"
                userInfrastructure -> database "Reads and writes the user tables" "SQL over TCP"
                oauthInfrastructure -> database "Reads and writes the OAuth tables" "SQL over TCP"
            }
        }
        socialProviders = softwareSystem "Social providers" "GitHub, Google, Facebook and Twitter: the OAuth 2 authorisation servers and account APIs that users sign in with." {
            tags "External"
        }
        apiClient -> system.service "Calls the REST and GraphQL API" "HTTP, JSON"
        system.service.userInfrastructure -> socialProviders "Exchanges authorisation codes and reads the account of the user" "HTTPS, OAuth 2 with PKCE"
    }
    views {
        systemContext system "SystemContext" "The service, its callers and the systems it depends on." {
            include *
            autolayout lr
        }
        container system "Containers" "The service binary and its database." {
            include *
            autolayout lr
        }
        component system.service "Components" "One component per workspace crate, grouped by bounded context and layer." {
            include *
            autolayout tb
        }
        styles {
            element "Person" {
                shape Person
            }
            element "Database" {
                shape Cylinder
            }
            element "External" {
                background #999999
                color #ffffff
            }
            element "Domain" {
                background #2e7d32
                color #ffffff
            }
            element "Application" {
                background #1565c0
                color #ffffff
            }
            element "Infrastructure" {
                background #6a1b9a
                color #ffffff
            }
        }
    }
}
