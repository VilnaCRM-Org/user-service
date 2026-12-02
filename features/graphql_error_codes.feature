Feature: GraphQL error codes
  In order to tell GraphQL errors apart in any language
  As a GraphQL client
  I want every domain, not-found, validation and HTTP-level error to carry a stable extensions.code

  Scenario: Updating a user with the wrong current password returns INVALID_PASSWORD
    Given I am authenticated as user "gql-code-auth1@test.com" with id "8be90127-9840-4235-a6da-39b8debfb111"
    And requesting to return user's id and email
    And user with id "8be90127-9840-4235-a6da-39b8debfb111" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb111" and password "wrongpassWORD1" to new email "gqlCodeWrong@mail.com"
    When graphQL request is send
    Then the graphql error code should be "INVALID_PASSWORD"
    And the graphql error status should be 400
    And the graphql error should have the path "updateUser"
    And graphql error message should be "Old password is invalid"

  Scenario: Updating a user with the wrong current password keeps the Ukrainian message
    Given I am authenticated as user "gql-code-auth2@test.com" with id "8be90127-9840-4235-a6da-39b8debfb111"
    And requesting to return user's id and email
    And with graphql language "uk"
    And user with id "8be90127-9840-4235-a6da-39b8debfb111" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb111" and password "wrongpassWORD1" to new email "gqlCodeWrongUk@mail.com"
    When graphQL request is send
    Then the graphql error code should be "INVALID_PASSWORD"
    And the graphql error status should be 400
    And graphql error message should be "Старий пароль невірний"

  Scenario: Updating an unknown user returns USER_NOT_FOUND
    Given I am authenticated as user "gql-code-auth3@test.com"
    And requesting to return user's id and email
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb112" and password "passWORD1" to new email "gqlCodeUnknown@mail.com"
    When graphQL request is send
    Then the graphql error code should be "USER_NOT_FOUND"
    And the graphql error status should be 404
    And the graphql error should have the path "updateUser"
    And graphql error message should be 'Item "/api/users/8be90127-9840-4235-a6da-39b8debfb112" not found.'

  Scenario: Deleting an unknown user returns USER_NOT_FOUND
    Given I am authenticated as user "gql-code-auth4@test.com"
    And requesting to return user's id
    And deleting user with id "8be90127-9840-4235-a6da-39b8debfb112"
    When graphQL request is send
    Then the graphql error code should be "USER_NOT_FOUND"
    And the graphql error status should be 404
    And the graphql error should have the path "deleteUser"

  Scenario: Resending the e-mail to an unknown user returns USER_NOT_FOUND
    Given I am authenticated as user "gql-code-auth5@test.com"
    And requesting to return user's id and email
    And resending email to user with id "8be90127-9840-4235-a6da-39b8debfb112"
    When graphQL request is send
    Then the graphql error code should be "USER_NOT_FOUND"
    And the graphql error status should be 404
    And the graphql error should have the path "resendEmailToUser"

  Scenario: Resending the e-mail to an unknown user returns USER_NOT_FOUND in Ukrainian
    Given I am authenticated as user "gql-code-auth6@test.com"
    And requesting to return user's id and email
    And with graphql language "uk"
    And resending email to user with id "8be90127-9840-4235-a6da-39b8debfb112"
    When graphQL request is send
    Then the graphql error code should be "USER_NOT_FOUND"
    And the graphql error status should be 404
    And graphql error message should be 'Елемент "/api/users/8be90127-9840-4235-a6da-39b8debfb112" не знайдено.'

  Scenario: Resending the e-mail twice returns CONFIRMATION_RESEND_TOO_SOON with retryAt
    Given I am authenticated as user "gql-code-auth7@test.com" with id "8be90127-9840-4235-a6da-39b8debfb113"
    And requesting to return user's id and email
    And user with id "8be90127-9840-4235-a6da-39b8debfb113" exists
    And resending email to user with id "8be90127-9840-4235-a6da-39b8debfb113"
    When graphQL request is send
    And graphQL request is send
    Then the graphql error code should be "CONFIRMATION_RESEND_TOO_SOON"
    And the graphql error status should be 429
    And the graphql error retryAt should be an ISO 8601 timestamp
    And the graphql error should have the path "resendEmailToUser"

  Scenario: Resending the e-mail twice returns CONFIRMATION_RESEND_TOO_SOON in Ukrainian
    Given I am authenticated as user "gql-code-auth8@test.com" with id "8be90127-9840-4235-a6da-39b8debfb114"
    And requesting to return user's id and email
    And with graphql language "uk"
    And user with id "8be90127-9840-4235-a6da-39b8debfb114" exists
    And resending email to user with id "8be90127-9840-4235-a6da-39b8debfb114"
    When graphQL request is send
    And graphQL request is send
    Then the graphql error code should be "CONFIRMATION_RESEND_TOO_SOON"
    And the graphql error retryAt should be an ISO 8601 timestamp

  Scenario: Confirming with an unknown token returns CONFIRMATION_TOKEN_NOT_FOUND
    Given I am authenticated as user "gql-code-auth9@test.com"
    And requesting to return user's id and email
    And confirming user with token "expiredToken" via graphQl
    When graphQL request is send
    Then the graphql error code should be "CONFIRMATION_TOKEN_NOT_FOUND"
    And the graphql error status should be 404
    And the graphql error should have the path "confirmUser"
    And graphql error message should be "Token not found"

  Scenario: Confirming with an unknown token returns CONFIRMATION_TOKEN_NOT_FOUND in Ukrainian
    Given I am authenticated as user "gql-code-auth10@test.com"
    And requesting to return user's id and email
    And with graphql language "uk"
    And confirming user with token "expiredToken" via graphQl
    When graphQL request is send
    Then the graphql error code should be "CONFIRMATION_TOKEN_NOT_FOUND"
    And graphql error message should be "Токен не знайдено"

  Scenario: Creating a user with a taken e-mail keeps the violation and carries EMAIL_ALREADY_REGISTERED
    Given I am authenticated as user "gql-code-auth11@test.com"
    And requesting to return user's id and email
    And user with email "gqlcodetaken@example.com" exists
    And creating user with email "gqlcodetaken@example.com" initials "name surname" password "passWORD1"
    When graphQL request is send
    Then the graphql error code should be "VALIDATION_FAILED"
    And the graphql error status should be 422
    And the graphql violation for path "email" should have the code "EMAIL_ALREADY_REGISTERED"
    And the graphql error should have the path "createUser"
    And graphql error message should be "email: This email address is already registered"

  Scenario: Creating a user with a taken e-mail carries EMAIL_ALREADY_REGISTERED in Ukrainian
    Given I am authenticated as user "gql-code-auth12@test.com"
    And requesting to return user's id and email
    And with graphql language "uk"
    And user with email "gqlcodetakenuk@example.com" exists
    And creating user with email "gqlcodetakenuk@example.com" initials "name surname" password "passWORD1"
    When graphQL request is send
    Then the graphql error code should be "VALIDATION_FAILED"
    And the graphql violation for path "email" should have the code "EMAIL_ALREADY_REGISTERED"
    And graphql error message should be "email: Ця email-адреса вже зареєстрована"

  Scenario: A validation error without a dedicated violation code still returns VALIDATION_FAILED
    Given I am authenticated as user "gql-code-auth13@test.com"
    And requesting to return user's id and email
    And creating user with email "graphqlTest" initials "name surname" password "passWORD1"
    When graphQL request is send
    Then the graphql error code should be "VALIDATION_FAILED"
    And the graphql error status should be 422

  Scenario: Confirming two-factor setup that was never started returns TWO_FACTOR_SETUP_NOT_INITIATED
    Given I am authenticated as user "gql-code-2fa1@test.com"
    When I send a GraphQL mutation "confirmTwoFactor" with code "123456"
    Then the graphql error code should be "TWO_FACTOR_SETUP_NOT_INITIATED"
    And the graphql error status should be 401

  Scenario: Disabling two-factor that is not enabled returns TWO_FACTOR_NOT_ENABLED
    Given I am authenticated as user "gql-code-2fa2@test.com"
    And user "gql-code-2fa2@test.com" does not have 2FA enabled
    When I send a GraphQL mutation "disableTwoFactor" with code "123456"
    Then the graphql error code should be "TWO_FACTOR_NOT_ENABLED"
    And the graphql error status should be 403

  Scenario: Confirming two-factor setup that was never started returns the same code in Ukrainian
    Given I am authenticated as user "gql-code-2fa3@test.com"
    And with graphql language "uk"
    When I send a GraphQL mutation "confirmTwoFactor" with code "123456"
    Then the graphql error code should be "TWO_FACTOR_SETUP_NOT_INITIATED"
    And the graphql error status should be 401

  Scenario: Setting up two-factor when it is already enabled returns TWO_FACTOR_ALREADY_ENABLED
    Given I am authenticated as user "gql-code-2fa4@test.com"
    And user "gql-code-2fa4@test.com" has 2FA enabled
    When I send a GraphQL mutation "setupTwoFactor"
    Then the graphql error code should be "TWO_FACTOR_ALREADY_ENABLED"
    And the graphql error status should be 409

  Scenario: Confirming two-factor setup with a wrong code returns TWO_FACTOR_CODE_INVALID
    Given I am authenticated as user "gql-code-2fa5@test.com"
    And I have completed 2FA setup
    When I send a GraphQL mutation "confirmTwoFactor" with code "000000"
    Then the graphql error code should be "TWO_FACTOR_CODE_INVALID"
    And the graphql error status should be 401
