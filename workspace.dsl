workspace {

    !identifiers hierarchical

    model {
        properties {
            "structurizr.groupSeparator" "/"
        }

        kafka = softwareSystem "Company Kafka Event Bus" "Shared event bus that replaces SQS; notification-service reads its single topic" "Apache Kafka" {
            tags "External" "MessageBroker"
        }
        notificationService = softwareSystem "Notification Service" "Reads account notification events from the Kafka bus and delivers them to the owner's notification bell" "Rust" {
            tags "External"
        }

        softwareSystem = softwareSystem "VilnaCRM" {
            userService = container "User Service" {

                group "Application" {
                    registerUserProcessor = component "RegisterUserProcessor" "Processes HTTP requests for user registration" "RequestProcessor" {
                        tags "Item"
                    }
                    confirmUserProcessor = component "ConfirmUserProcessor" "Processes HTTP requests for user confirmation" "RequestProcessor" {
                        tags "Item"
                    }
                    userPatchProcessor = component "UserPatchProcessor" "Processes HTTP requests for updating user" "RequestProcessor" {
                        tags "Item"
                    }
                    userPutProcessor = component "UserPutProcessor" "Processes HTTP requests for replacing user" "RequestProcessor" {
                        tags "Item"
                    }
                    updateUserResolver = component "UpdateUserResolver" "Processes GraphQL requests for updating user" "MutationResolver" {
                        tags "Item"
                    }
                    registerUserResolver = component "RegisterUserResolver" "Processes GraphQL requests for user registration" "MutationResolver" {
                        tags "Item"
                    }
                    confirmUserResolver = component "ConfirmUserResolver" "Processes GraphQL requests for user confirmation" "MutationResolver" {
                        tags "Item"
                    }
                    setPasswordResolver = component "SetPasswordMutationResolver" "Processes GraphQL requests that set the first password of an account" "MutationResolver" {
                        tags "Item"
                    }
                    emailChangeResolvers = component "EmailChangeMutationResolvers" "Process GraphQL requests that confirm or cancel a pending e-mail change" "MutationResolver" {
                        tags "Item"
                    }
                    updateUserCommandHandler = component "UpdateUserCommandHandler" "Handles UpdateUserCommand" "CommandHandler" {
                        tags "Item"
                    }
                    stepUpAuthenticationValidator = component "StepUpAuthenticationValidator" "Checks a recent sign-in and the second factor for sensitive account changes" "Validator" {
                        tags "Item"
                    }
                    setPasswordCommandHandler = component "SetPasswordCommandHandler" "Handles SetPasswordCommand" "CommandHandler" {
                        tags "Item"
                    }
                    emailChangeCommandHandlers = component "EmailChangeCommandHandlers" "Handle ConfirmEmailChangeCommand and CancelEmailChangeCommand" "CommandHandler" {
                        tags "Item"
                    }
                    emailChangeRequestedEventSubscriber = component "EmailChangeRequestedEventSubscriber" "Handles EmailChangeRequestedEvent" "EventSubscriber" {
                        tags "Item"
                    }
                    confirmUserCommandHandler = component "ConfirmUserCommandHandler" "Handles ConfirmUserCommand" "CommandHandler" {
                        tags "Item"
                    }
                    registerUserCommandHandler = component "RegisterUserCommandHandler" "Handles RegisterUserCommand" "CommandHandler" {
                        tags "Item"
                    }
                    sendConfirmationEmailCommandHandler = component "SendConfirmationEmailCommandHandler" "Handles " "CommandHandler" {
                        tags "Item"
                    }
                    userRegisteredEventSubscriber = component "UserRegisteredEventSubscriber" "Handles UserRegisteredEvent" "EventSubscriber" {
                        tags "Item"
                    }
                    userConfirmedEventSubscriber = component "UserConfirmedEventSubscriber" "Handles UserConfirmedEvent" "EventSubscriber" {
                        tags "Item"
                    }
                    confirmationEmailSentEventSubscriber = component "ConfirmationEmailSentEventSubscriber" "Handles ConfirmationEmailSentEvent" "EventSubscriber" {
                        tags "Item"

                    }
                    emailChangedEventSubscriber = component "EmailChangedEventSubscriber" "Handles EmailChangedEvent" "EventSubscriber" {
                        tags "Item"
                    }
                    passwordChangedEventSubscriber = component "PasswordChangedEventSubscriber" "Handles PasswordChangedEvent" "EventSubscriber" {
                        tags "Item"
                    }
                    passkeyProcessors = component "PasskeyProcessors" "Process HTTP requests for passkey options and for sign-up, sign-in and registration completion" "RequestProcessor" {
                        tags "Item"
                    }
                    passkeyMutationResolvers = component "PasskeyMutationResolvers" "Process GraphQL requests for passkey options and for sign-up, sign-in and registration completion" "MutationResolver" {
                        tags "Item"
                    }
                    startPasskeyCommandHandlers = component "StartPasskeyCommandHandlers" "Handle StartPasskeySignUpCommand, StartPasskeySignInCommand and StartPasskeyRegistrationCommand by storing a ceremony challenge" "CommandHandler" {
                        tags "Item"
                    }
                    completePasskeyCommandHandlers = component "CompletePasskeyCommandHandlers" "Handle CompletePasskeySignUpCommand, CompletePasskeySignInCommand and CompletePasskeyRegistrationCommand after verifying the WebAuthn credential" "CommandHandler" {
                        tags "Item"
                    }
                    passkeyAccountLockoutValidator = component "PasskeyAccountLockoutValidator" "Rejects passkey sign-in of a locked account like password sign-in" "Validator" {
                        tags "Item"
                    }
                    userAvatarUploadProcessor = component "UserAvatarUploadProcessor" "Processes HTTP multipart requests that upload or replace the profile photo" "RequestProcessor" {
                        tags "Item"
                    }
                    userAvatarRemoveProcessor = component "UserAvatarRemoveProcessor" "Processes HTTP requests that remove the profile photo" "RequestProcessor" {
                        tags "Item"
                    }
                    removeAvatarResolver = component "RemoveAvatarMutationResolver" "Processes GraphQL requests that remove the profile photo" "MutationResolver" {
                        tags "Item"
                    }
                    uploadUserAvatarCommandHandler = component "UploadUserAvatarCommandHandler" "Handles UploadUserAvatarCommand" "CommandHandler" {
                        tags "Item"
                    }
                    removeUserAvatarCommandHandler = component "RemoveUserAvatarCommandHandler" "Handles RemoveUserAvatarCommand" "CommandHandler" {
                        tags "Item"
                    }
                    avatarController = component "AvatarController" "Serves stored profile photos publicly with safe headers" "Controller" {
                        tags "Item"
                    }
                    accountNotificationEventSubscriber = component "AccountNotificationEventSubscriber" "Queues one notification event per password, password-reset, e-mail, name, 2FA and session-revocation change, without secrets or e-mail addresses" "EventSubscriber" {
                        tags "Item"
                    }
                    idempotentMessageGuard = component "IdempotentMessageGuard" "Runs the work of a message while its lease is active and, once it succeeded, at most once: skips a processed message, reports a message held by another worker as busy (the caller reschedules it without spending a retry) and releases a failed one. The lease fences only the claim record, not side effects of a stalled worker" "Guard" {
                        tags "Item"
                    }
                    busyMessageRescheduler = component "BusyMessageRescheduler" "Sends a message that another worker holds again after the lease, through the default bus (injected lazily because the idempotency middleware is part of it), keeping the remembered RedeliveryStamp so the retry count is not reset" "Rescheduler" {
                        tags "Item"
                    }
                    publishAccountNotificationMessageHandler = component "PublishAccountNotificationMessageHandler" "Writes a queued account notification to the Kafka bus; a failure makes Messenger retry it" "MessageHandler" {
                        tags "Item"
                    }
                }

                group "Domain" {
                    user = component "User" "Represents user" "Entity" {
                        tags "Item"
                    }
                    token = component "ConfirmationToken" "Represents confirmation token" "Entity" {
                        tags "Item"
                    }
                    passkeyChallenge = component "PasskeyChallenge" "Represents a short-lived WebAuthn ceremony challenge" "Entity" {
                        tags "Item"
                    }
                    passkeyCredential = component "PasskeyCredential" "Represents a registered passkey credential record" "Entity" {
                        tags "Item"
                    }
                    emailChangeRequest = component "EmailChangeRequest" "Represents a pending e-mail change with hashed confirmation and cancellation tokens" "Entity" {
                        tags "Item"
                    }
                }

                group "Infrastructure" {
                    userRepository = component "MariaDBUserRepository" "Manages access to users" "Repository" {
                        tags "Item"
                    }
                    tokenRepository = component "RedisTokenRepository" "Manages access to confirmation tokens" "Repository" {
                        tags "Item"
                    }
                    passkeyChallengeRepository = component "MongoDBPasskeyChallengeRepository" "Manages access to passkey challenges" "Repository" {
                        tags "Item"
                    }
                    passkeyCredentialRepository = component "MongoDBPasskeyCredentialRepository" "Manages access to passkey credentials" "Repository" {
                        tags "Item"
                    }
                    passkeyCredentialValidator = component "PasskeyCredentialValidator" "Verifies WebAuthn attestations and assertions behind the Application port" "Validator" {
                        tags "Item"
                    }
                    avatarImageNormalizer = component "GdAvatarImageNormalizer" "Validates uploads by content and re-encodes them to a metadata-free 512x512 WebP" "Adapter" {
                        tags "Item"
                    }
                    avatarStorage = component "S3AvatarStorage" "Implements AvatarStorageInterface on an S3 bucket (LocalFilesystemAvatarStorage is the dev and test driver)" "Adapter" {
                        tags "Item"
                    }
                    emailChangeRequestRepository = component "MongoDBEmailChangeRequestRepository" "Manages access to pending e-mail changes" "Repository" {
                        tags "Item"
                    }
                    mailer = component "Symfony Mailer" "Manages sending of emails" {
                        tags "Item"
                    }
                    messenger = component "Symfony Messenger" "Manages background tasks" {
                        tags "Item"
                    }
                    rdKafkaBusEnvelopePublisher = component "RdKafkaBusEnvelopePublisher" "Publishes bus envelopes to Kafka with an idempotent, acks=all producer" "Publisher" {
                        tags "Item"
                    }
                    idempotentMessageMiddleware = component "IdempotentMessageMiddleware" "Claims the key of every received message that has one (IdempotentMessageInterface or IdempotencyStamp) so a redelivery is skipped, a message held by another worker is re-dispatched with a delay of the lease, keeping its key and retry count, and a failed one is released. Messages without a key (legacy messages queued before deploy) and SelfGuardedMessageInterface messages (UserRegisteredMessage, guarded by its batch handler) pass through without this guard" "Middleware" {
                        tags "Item"
                    }
                    mongoDBProcessedMessageRepository = component "MongoDBProcessedMessageRepository" "Claims, completes and releases message keys with atomic MongoDB operations and a lease" "Repository" {
                        tags "Item"
                    }
                }

                avatarBucket = component "Avatar Bucket" "Stores re-encoded profile photos (AWS S3 or an S3-compatible store)" "S3 bucket" {
                    tags "Database"
                }
                avatarCdn = component "Avatar CDN" "Serves the profile photos to clients from the bucket" "CDN" {
                    tags "Item"
                }
                database = component "Database" "Stores user, information, hashed authentication credentials, access rights, oauth credentials, etc." "MariaDB" {
                    tags "Database"
                }
                cache = component "Cache" "Stores confirmation token, doctrine query cache" "Elasticache" {
                    tags "Cache"
                }
                sqs = component "AWS SQS" "Message broker for sending emails" "AWS SQS" {
                    tags "MessageBroker"
                }

                passkeyChallengesCollection = component "Passkey challenges" "Stores single-use passkey ceremony challenges with a TTL index on expires_at" "MongoDB collection passkey_challenges" {
                    tags "Database"
                }
                passkeyCredentialsCollection = component "Passkey credentials" "Stores passkey credential records with unique credential_id and user_id lookup indexes" "MongoDB collection passkey_credentials" {
                    tags "Database"
                }
                processedMessagesCollection = component "Processed messages" "Stores the key of every consumed message with a TTL index on expires_at, so a redelivery is recognised" "MongoDB collection processed_messages" {
                    tags "Database"
                }
                webauthnLibrary = component "WebAuthn library" "Verifies WebAuthn attestation and assertion responses and serializes ceremony options" "web-auth/webauthn-lib" {
                    tags "Item"
                }

                notificationEventsStream = component "Notification events stream" "Redis stream that relays account notifications from the request to the Kafka write, with retries and a failure transport" "Redis Streams" {
                    tags "MessageBroker"
                }

                ses = component "Amazon SES" "Optional configured email delivery via task credentials" "SES API" {
                    tags "Item"
                }

                registerUserProcessor -> registerUserCommandHandler "dispatches RegisterUserCommand"
                registerUserResolver -> registerUserCommandHandler "dispatches RegisterUserCommand"
                confirmUserProcessor -> confirmUserCommandHandler "dispatches ConfirmUserCommand"
                confirmUserResolver -> confirmUserCommandHandler "dispatches ConfirmUserCommand"
                confirmUserCommandHandler -> userConfirmedEventSubscriber "publishes UserConfirmedEvent"
                registerUserCommandHandler -> userRegisteredEventSubscriber "publishes UserRegisteredEvent"
                registerUserCommandHandler -> user "creates"
                updateUserCommandHandler -> emailChangedEventSubscriber "publishes EmailChangedEvent"
                updateUserCommandHandler -> passwordChangedEventSubscriber "publishes PasswordChangedEvent"
                updateUserCommandHandler -> emailChangeRequestedEventSubscriber "publishes EmailChangeRequestedEvent"
                updateUserCommandHandler -> stepUpAuthenticationValidator "requires a recent sign-in and second factor for e-mail changes"
                setPasswordResolver -> setPasswordCommandHandler "dispatches SetPasswordCommand"
                setPasswordCommandHandler -> stepUpAuthenticationValidator "requires a recent sign-in and second factor"
                setPasswordCommandHandler -> passwordChangedEventSubscriber "publishes PasswordChangedEvent"
                emailChangeResolvers -> emailChangeCommandHandlers "dispatches ConfirmEmailChangeCommand or CancelEmailChangeCommand"
                emailChangeCommandHandlers -> emailChangedEventSubscriber "publishes EmailChangedEvent"
                emailChangeRequestedEventSubscriber -> emailChangeRequest "creates"
                emailChangeRequestedEventSubscriber -> messenger "adds confirmation and notification emails to queue"
                emailChangedEventSubscriber -> messenger "adds notification of the old address to queue"
                emailChangeRequestRepository -> emailChangeRequest "save and load"
                emailChangeRequestRepository -> database "accesses data"
                userRegisteredEventSubscriber -> sendConfirmationEmailCommandHandler "dispatches SendConfirmationEmailCommand"
                sendConfirmationEmailCommandHandler -> confirmationEmailSentEventSubscriber "publishes ConfirmationEmailSentEvent"
                passwordChangedEventSubscriber -> messenger "adds email to queue"
                confirmationEmailSentEventSubscriber -> messenger "adds email to queue"
                messenger -> mailer "delivers queued emails via transport"
                userPatchProcessor -> updateUserCommandHandler "dispatches UpdateUserCommand"
                userPutProcessor -> updateUserCommandHandler "dispatches UpdateUserCommand"
                updateUserResolver -> updateUserCommandHandler "dispatches UpdateUserCommand"
                confirmationEmailSentEventSubscriber -> token "creates"
                userConfirmedEventSubscriber -> token "deletes"
                userRepository -> user "save and load"
                tokenRepository -> token "save and load"
                userRepository -> database "accesses data"
                tokenRepository -> cache "accesses data"
                passkeyProcessors -> startPasskeyCommandHandlers "dispatches Start*Passkey* commands"
                passkeyProcessors -> completePasskeyCommandHandlers "dispatches Complete*Passkey* commands"
                passkeyMutationResolvers -> startPasskeyCommandHandlers "dispatches Start*Passkey* commands"
                passkeyMutationResolvers -> completePasskeyCommandHandlers "dispatches Complete*Passkey* commands"
                startPasskeyCommandHandlers -> passkeyChallenge "creates"
                completePasskeyCommandHandlers -> passkeyChallenge "claims and deletes"
                completePasskeyCommandHandlers -> passkeyCredential "creates and updates usage"
                completePasskeyCommandHandlers -> passkeyAccountLockoutValidator "checks account lockout before sign-in"
                completePasskeyCommandHandlers -> passkeyCredentialValidator "verifies credentials"
                passkeyAccountLockoutValidator -> cache "reads account lockout state"
                passkeyCredentialValidator -> webauthnLibrary "verifies attestations and assertions"
                passkeyChallengeRepository -> passkeyChallenge "save and load"
                passkeyCredentialRepository -> passkeyCredential "save and load"
                passkeyChallengeRepository -> passkeyChallengesCollection "accesses data"
                passkeyCredentialRepository -> passkeyCredentialsCollection "accesses data"
                messenger -> sqs "publishes and consumes queued messages"
                userAvatarUploadProcessor -> uploadUserAvatarCommandHandler "dispatches UploadUserAvatarCommand"
                userAvatarRemoveProcessor -> removeUserAvatarCommandHandler "dispatches RemoveUserAvatarCommand"
                removeAvatarResolver -> removeUserAvatarCommandHandler "dispatches RemoveUserAvatarCommand"
                uploadUserAvatarCommandHandler -> avatarImageNormalizer "validates and re-encodes the image"
                uploadUserAvatarCommandHandler -> avatarStorage "stores the object through AvatarStorageInterface"
                uploadUserAvatarCommandHandler -> user "changes the avatar"
                removeUserAvatarCommandHandler -> avatarStorage "deletes the object through AvatarStorageInterface"
                removeUserAvatarCommandHandler -> user "removes the avatar"
                avatarController -> avatarStorage "reads the object"
                avatarStorage -> avatarBucket "reads, writes and deletes objects" "S3 API"
                avatarCdn -> avatarBucket "reads objects (origin)" "HTTPS"
                updateUserCommandHandler -> accountNotificationEventSubscriber "publishes PasswordChangedEvent, EmailChangedEvent, UserUpdatedEvent and AllSessionsRevokedEvent"
                accountNotificationEventSubscriber -> messenger "queues PublishAccountNotificationMessage"
                messenger -> notificationEventsStream "stores and redelivers account notifications"
                messenger -> idempotentMessageMiddleware "passes received messages through; messages without a key and self-guarded messages are not guarded here"
                idempotentMessageMiddleware -> idempotentMessageGuard "runs received messages that have a key through"
                idempotentMessageMiddleware -> busyMessageRescheduler "remembers the retry count of a received self-guarded message and asks to re-dispatch a message held by another worker"
                busyMessageRescheduler -> messenger "re-dispatches a message held by another worker with a delay of the lease, without spending a retry"
                idempotentMessageGuard -> mongoDBProcessedMessageRepository "claims message keys, then completes and releases them with the claim token, using"
                mongoDBProcessedMessageRepository -> processedMessagesCollection "accesses data"
                messenger -> publishAccountNotificationMessageHandler "delivers queued account notifications to"
                publishAccountNotificationMessageHandler -> rdKafkaBusEnvelopePublisher "publishes the envelope with"
                rdKafkaBusEnvelopePublisher -> kafka "writes id, type, occurredAt, userId and data records" "Kafka protocol"
                mailer -> ses "sends email when SES API transport is configured" "HTTPS API"
            }
        }

        kafka -> notificationService "delivers account notification events to" "Kafka protocol"
    }

    views {
        component softwareSystem.userService "Components_All" {
            include *
        }

        styles {
            element "Item" {
                color white
                background #34abeb
            }
            element "Database" {
                color white
                shape cylinder
                background #34abeb
            }
            element "Cache" {
                color white
                shape cylinder
                background #34abeb
            }
            element "MessageBroker" {
                color white
                shape pipe
                background #34abeb
            }
            element "External" {
                color white
                background #8a8a8a
            }
        }
    }
}
