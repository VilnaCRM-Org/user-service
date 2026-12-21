Feature: Text input with a NUL character
  In order to keep the API from failing on text that PostgreSQL cannot store
  As an API client
  I want every text input that holds U+0000 to be rejected as a validation error, never a server error

  Scenario: Passkey sign-up options with a NUL character in the initials is rejected
    When POST request is send to "/api/passkeys/signup/options" with content type "application/ld+json" and body:
      """
      {"email": "nul-passkey@test.com", "initials": "A\u0000B", "displayName": "A\u0000B"}
      """
    Then the response status code should be 422

  Scenario: Passkey sign-up options with a NUL character in the display name is rejected
    When POST request is send to "/api/passkeys/signup/options" with body:
      """
      {"email": "nul-passkey@test.com", "initials": "AB", "displayName": "A\u0000B"}
      """
    Then the response status code should be 422

  Scenario: Registration with a NUL character in the initials is rejected
    When POST request is send to "/api/users" with body:
      """
      {"email": "nul-user@test.com", "initials": "A\u0000B", "password": "passWORD1"}
      """
    Then the response status code should be 422

  Scenario: Registration with a NUL character in the password is rejected
    When POST request is send to "/api/users" with body:
      """
      {"email": "nul-user@test.com", "initials": "AB", "password": "passWORD1\u0000"}
      """
    Then the response status code should be 422

  Scenario: Registration with a NUL character in the e-mail address is rejected
    When POST request is send to "/api/users" with body:
      """
      {"email": "nul\u0000user@test.com", "initials": "AB", "password": "passWORD1"}
      """
    Then the response status code should be 422

  Scenario: Sign-in with a NUL character in the e-mail address is rejected
    When POST request is send to "/api/signin" with body:
      """
      {"email": "a\u0000@test.com", "password": "passWORD1"}
      """
    Then the response status code should be 422

  Scenario: Sign-in with a NUL character in the password is rejected
    When POST request is send to "/api/signin" with body:
      """
      {"email": "a@test.com", "password": "pass\u0000WORD1"}
      """
    Then the response status code should be 422

  Scenario: Second sign-in step with a NUL character in the pending session is rejected
    When POST request is send to "/api/signin/2fa" with body:
      """
      {"pendingSessionId": "a\u0000b", "twoFactorCode": "123456"}
      """
    Then the response status code should be 422

  Scenario: Token refresh with a NUL character in the refresh token is rejected
    When POST request is send to "/api/token" with body:
      """
      {"refreshToken": "a\u0000b"}
      """
    Then the response status code should be 422

  Scenario: Confirmation with a NUL character in the token is rejected
    When PATCH request is send to "/api/users/confirm" with content type "application/merge-patch+json" and body:
      """
      {"token": "a\u0000b"}
      """
    Then the response status code should be 422

  Scenario: Password reset request with a NUL character in the e-mail address is rejected
    When POST request is send to "/api/reset-password" with body:
      """
      {"email": "a\u0000@test.com"}
      """
    Then the response status code should be 422

  Scenario: Password reset confirmation with a NUL character in the token is rejected
    When POST request is send to "/api/reset-password/confirm" with body:
      """
      {"token": "a\u0000b", "newPassword": "passWORD1", "confirmNewPassword": "passWORD1"}
      """
    Then the response status code should be 422

  Scenario: Passkey sign-in completion with a NUL character in the challenge identifier is rejected
    When POST request is send to "/api/passkeys/signin/complete" with body:
      """
      {"challengeId": "a\u0000b", "credential": {"id": "x"}}
      """
    Then the response status code should be 422

  Scenario: Passkey sign-up completion with a NUL character in the label is rejected
    When POST request is send to "/api/passkeys/signup/complete" with body:
      """
      {"challengeId": "abc", "credential": {"id": "x"}, "label": "a\u0000b"}
      """
    Then the response status code should be 422

  Scenario: A NUL character inside the credential of a passkey is rejected
    When POST request is send to "/api/passkeys/signup/complete" with body:
      """
      {"challengeId": "abc", "credential": {"id": "x\u0000y"}}
      """
    Then the response status code should be 422

  Scenario: A provider name with a NUL character in the path is rejected
    When GET request is send to "/api/auth/social/gi%00thub"
    Then the response status code should be 422

  Scenario: A NUL character in a field of the token endpoint form is rejected
    When POST request is send to "/api/oauth/token" with content type "application/x-www-form-urlencoded" and body:
      """
      grant_type=client_credentials&client_id=a%00b&client_secret=c
      """
    Then the response status code should be 401

  Scenario: A NUL character in a JSON field of the token endpoint is rejected
    When POST request is send to "/api/oauth/token" with body:
      """
      {"grant_type": "client_credentials", "client_id": "a\u0000b", "client_secret": "c"}
      """
    Then the response status code should be 401

  Scenario: A NUL character in a GraphQL variable is rejected
    When POST request is send to "/api/graphql" with body:
      """
      {"query": "mutation($i: createUserInput!) { createUser(input: $i) { user { id } } }", "variables": {"i": {"email": "nul-gql@test.com", "initials": "A\u0000B", "password": "passWORD1"}}}
      """
    Then the response status code should be 422

  Scenario: A NUL character in a GraphQL literal is rejected
    When the GraphQL operation is sent:
      """
      mutation { createUser(input: {email: "nul-gql@test.com", initials: "A\u0000B", password: "passWORD1"}) { user { id } } }
      """
    Then the response status code should be 422
