Feature: Consent at sign-up and the daily limits of the sign-up mails
  In order to prove what a person agreed to, and to keep mails for password resets
  As the operator of the service
  I want the accepted privacy version stored and the sign-up mails of a day limited

  Scenario: The accepted privacy version is stored with the account
    When POST request is send to "/api/users" with body:
      """
      {"email": "consent@test.com", "initials": "name surname", "password": "passWORD1", "acceptedPrivacyVersion": "2026-12-01"}
      """
    Then the response status code should be 201
    And the response should not contain "2026-12-01"
    And the account "consent@test.com" should have accepted the privacy version "2026-12-01"

  Scenario: A sign-up without a privacy version still works and records none
    When POST request is send to "/api/users" with body:
      """
      {"email": "consent-none@test.com", "initials": "name surname", "password": "passWORD1"}
      """
    Then the response status code should be 201
    And the account "consent-none@test.com" should have no accepted privacy version

  Scenario: A privacy version that the service does not know is refused
    When POST request is send to "/api/users" with body:
      """
      {"email": "consent-old@test.com", "initials": "name surname", "password": "passWORD1", "acceptedPrivacyVersion": "2020-01-01"}
      """
    Then the response status code should be 422
    And the response should be RFC 7807 problem+json
    And the response should contain "PRIVACY_VERSION_UNKNOWN"
    And no account "consent-old@test.com" should exist

  Scenario: The accepted privacy version is stored by the GraphQL mutation
    When POST request is send to "/api/graphql" with body:
      """
      {"query": "mutation($i: createUserInput!) { createUser(input: $i) { user { id } } }", "variables": {"i": {"email": "consent-gql@test.com", "initials": "name surname", "password": "passWORD1", "acceptedPrivacyVersion": "2026-12-01"}}}
      """
    Then the response status code should be 200
    And the account "consent-gql@test.com" should have accepted the privacy version "2026-12-01"

  Scenario: A privacy version that the service does not know is refused by the GraphQL mutation
    When POST request is send to "/api/graphql" with body:
      """
      {"query": "mutation($i: createUserInput!) { createUser(input: $i) { user { id } } }", "variables": {"i": {"email": "consent-gql-old@test.com", "initials": "name surname", "password": "passWORD1", "acceptedPrivacyVersion": "2020-01-01"}}}
      """
    Then the graphql error code should be "VALIDATION_FAILED"
    And the graphql violation for path "acceptedPrivacyVersion" should have the code "PRIVACY_VERSION_UNKNOWN"
    And no account "consent-gql-old@test.com" should exist

  Scenario: The last sign-up mail of the day is still sent
    Given 199 sign-up mails have been ordered today
    When POST request is send to "/api/users" with body:
      """
      {"email": "mail-200@test.com", "initials": "name surname", "password": "passWORD1"}
      """
    Then the response status code should be 201

  Scenario: A sign-up after the last mail of the day is refused with a code
    Given 200 sign-up mails have been ordered today
    When POST request is send to "/api/users" with body:
      """
      {"email": "mail-201@test.com", "initials": "name surname", "password": "passWORD1"}
      """
    Then the response status code should be 429
    And the response should be RFC 7807 problem+json
    And the response should contain "SIGNUP_DAILY_LIMIT_REACHED"
    And the "Retry-After" header value should be a positive integer
    And no account "mail-201@test.com" should exist

  Scenario: The GraphQL mutation after the last mail of the day is refused with a code
    Given 200 sign-up mails have been ordered today
    When POST request is send to "/api/graphql" with body:
      """
      {"query": "mutation($i: createUserInput!) { createUser(input: $i) { user { id } } }", "variables": {"i": {"email": "mail-gql@test.com", "initials": "name surname", "password": "passWORD1"}}}
      """
    Then the graphql error code should be "SIGNUP_DAILY_LIMIT_REACHED"
    And no account "mail-gql@test.com" should exist

  Scenario: A password reset is not stopped by the daily limit of the sign-up mails
    Given user with email "mail-reset@test.com" exists
    And 200 sign-up mails have been ordered today
    When POST request is send to "/api/reset-password" with body:
      """
      {"email": "mail-reset@test.com"}
      """
    Then the response status code should not be 429

  Scenario: One client that used up its sign-ups of the day is refused with another code
    Given 20 sign-ups have been sent from the same IP today
    When POST request is send to "/api/users" with body:
      """
      {"email": "client-21@test.com", "initials": "name surname", "password": "passWORD1"}
      """
    Then the response status code should be 429
    And the response should contain "SIGNUP_CLIENT_LIMIT_REACHED"
    And no account "client-21@test.com" should exist

  Scenario: One client that used up its sign-ups of the day is refused by the GraphQL endpoint too
    Given 20 sign-ups have been sent from the same IP today
    When POST request is send to "/api/graphql" with body:
      """
      {"query": "mutation($i: createUserInput!) { createUser(input: $i) { user { id } } }", "variables": {"i": {"email": "client-gql@test.com", "initials": "name surname", "password": "passWORD1"}}}
      """
    Then the response status code should be 429
    And the response should contain "SIGNUP_CLIENT_LIMIT_REACHED"
