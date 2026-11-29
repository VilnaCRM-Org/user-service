workspace {

    !identifiers hierarchical

    model {
        properties {
            "structurizr.groupSeparator" "/"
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
                    updateUserCommandHandler = component "UpdateUserCommandHandler" "Handles UpdateUserCommand" "CommandHandler" {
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
                    mailer = component "Symfony Mailer" "Manages sending of emails" {
                        tags "Item"
                    }
                    messenger = component "Symfony Messenger" "Manages background tasks" {
                        tags "Item"
                    }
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
                webauthnLibrary = component "WebAuthn library" "Verifies WebAuthn attestation and assertion responses and serializes ceremony options" "web-auth/webauthn-lib" {
                    tags "Item"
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
                emailChangedEventSubscriber -> sendConfirmationEmailCommandHandler "dispatches SendConfirmationEmailCommand"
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
                mailer -> ses "sends email when SES API transport is configured" "HTTPS API"
            }
        }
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
        }
    }
}
