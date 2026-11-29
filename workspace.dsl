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
                }

                group "Domain" {
                    user = component "User" "Represents user" "Entity" {
                        tags "Item"
                    }
                    token = component "ConfirmationToken" "Represents confirmation token" "Entity" {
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
                    avatarImageNormalizer = component "GdAvatarImageNormalizer" "Validates uploads by content and re-encodes them to a metadata-free 512x512 WebP" "Adapter" {
                        tags "Item"
                    }
                    avatarStorage = component "S3AvatarStorage" "Implements AvatarStorageInterface on an S3 bucket (LocalFilesystemAvatarStorage is the dev and test driver)" "Adapter" {
                        tags "Item"
                    }
                    mailer = component "Symfony Mailer" "Manages sending of emails" {
                        tags "Item"
                    }
                    messenger = component "Symfony Messenger" "Manages background tasks" {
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
