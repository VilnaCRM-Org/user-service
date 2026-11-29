Feature: Two-factor status on the User resource
  In order to render the right 2FA settings state without calling a mutation
  As the signed-in owner of an account
  I want to read twoFactorEnabled on my own user and nobody else's

  # REST

  Scenario: Owner reads twoFactorEnabled as false before enabling 2FA via REST
    Given I am authenticated as user "tfe-rest-off@test.com" with id "8be90127-9840-4235-a6da-39b8debfb601"
    And user "tfe-rest-off@test.com" does not have 2FA enabled
    When GET request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb601"
    Then the response status code should be 200
    And the response field "twoFactorEnabled" should be false

  Scenario: Owner reads twoFactorEnabled as true after enabling 2FA via REST
    Given I am authenticated as user "tfe-rest-on@test.com" with id "8be90127-9840-4235-a6da-39b8debfb602"
    And user "tfe-rest-on@test.com" has 2FA enabled
    When GET request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb602"
    Then the response status code should be 200
    And the response field "twoFactorEnabled" should be true

  Scenario: Owner reads twoFactorEnabled as false again after disabling 2FA via REST
    Given I am authenticated as user "tfe-rest-cycle@test.com" with id "8be90127-9840-4235-a6da-39b8debfb603"
    And user "tfe-rest-cycle@test.com" has 2FA enabled
    And user "tfe-rest-cycle@test.com" does not have 2FA enabled
    When GET request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb603"
    Then the response status code should be 200
    And the response field "twoFactorEnabled" should be false

  Scenario: Owner sees twoFactorEnabled in the user collection via REST
    Given I am authenticated as user "tfe-rest-list@test.com" with id "8be90127-9840-4235-a6da-39b8debfb604"
    And user "tfe-rest-list@test.com" has 2FA enabled
    When GET request is send to "/api/users"
    Then the response status code should be 200
    And the first listed user's twoFactorEnabled should be true

  Scenario: Anonymous registration response does not expose twoFactorEnabled via REST
    Given creating user with email "tfe-rest-register@test.com", initials "name surname", password "passWORD1"
    When POST request is send to "/api/users"
    Then the response status code should be 201
    And the response should not contain "twoFactorEnabled"

  Scenario: Another user cannot read twoFactorEnabled via REST
    Given I am authenticated as user "tfe-rest-intruder@test.com" with id "8be90127-9840-4235-a6da-39b8debfb605"
    And user with id "8be90127-9840-4235-a6da-39b8debfb606" exists
    When GET request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb606"
    Then the response status code should be 403
    And the response should not contain "twoFactorEnabled"

  Scenario: Owner PATCH response contains twoFactorEnabled via REST
    Given I am authenticated as user "tfe-rest-patch@test.com" with id "8be90127-9840-4235-a6da-39b8debfb607"
    And user with id "8be90127-9840-4235-a6da-39b8debfb607" and password "passWORD1" exists
    And updating user with email "tfe-rest-patched@test.com", initials "name", oldPassword "passWORD1", newPassword "passWORD2"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb607"
    Then the response status code should be 200
    And the response field "twoFactorEnabled" should be false

  # GraphQL

  Scenario: Owner reads twoFactorEnabled as false before enabling 2FA via GraphQL
    Given I am authenticated as user "tfe-gql-off@test.com" with id "8be90127-9840-4235-a6da-39b8debfb611"
    And user "tfe-gql-off@test.com" does not have 2FA enabled
    And requesting to return user's id and twoFactorEnabled
    And getting user with id "8be90127-9840-4235-a6da-39b8debfb611"
    When graphQL request is send
    Then the queried user's twoFactorEnabled should be "false"

  Scenario: Owner reads twoFactorEnabled as true after enabling 2FA via GraphQL
    Given I am authenticated as user "tfe-gql-on@test.com" with id "8be90127-9840-4235-a6da-39b8debfb612"
    And user "tfe-gql-on@test.com" has 2FA enabled
    And requesting to return user's id and twoFactorEnabled
    And getting user with id "8be90127-9840-4235-a6da-39b8debfb612"
    When graphQL request is send
    Then the queried user's twoFactorEnabled should be "true"

  Scenario: Owner reads twoFactorEnabled as false again after disabling 2FA via GraphQL
    Given I am authenticated as user "tfe-gql-cycle@test.com" with id "8be90127-9840-4235-a6da-39b8debfb613"
    And user "tfe-gql-cycle@test.com" has 2FA enabled
    And user "tfe-gql-cycle@test.com" does not have 2FA enabled
    And requesting to return user's id and twoFactorEnabled
    And getting user with id "8be90127-9840-4235-a6da-39b8debfb613"
    When graphQL request is send
    Then the queried user's twoFactorEnabled should be "false"

  Scenario: Owner sees twoFactorEnabled in the user collection via GraphQL
    Given I am authenticated as user "tfe-gql-list@test.com" with id "8be90127-9840-4235-a6da-39b8debfb614"
    And user "tfe-gql-list@test.com" has 2FA enabled
    And requesting to return user's id and twoFactorEnabled
    And getting collection of users
    When graphQL request is send
    Then the listed user's twoFactorEnabled should be "true"

  Scenario: Another user cannot read twoFactorEnabled via GraphQL
    Given I am authenticated as user "tfe-gql-intruder@test.com" with id "8be90127-9840-4235-a6da-39b8debfb615"
    And user with id "8be90127-9840-4235-a6da-39b8debfb616" exists
    And requesting to return user's id and twoFactorEnabled
    And getting user with id "8be90127-9840-4235-a6da-39b8debfb616"
    When graphQL request is send
    Then the GraphQL response should contain an authorization error

  Scenario: A caller gets null twoFactorEnabled for a freshly created user via GraphQL
    Given I am authenticated as user "tfe-gql-creator@test.com"
    And requesting to return user's id and twoFactorEnabled
    And creating user with email "tfe-gql-created@test.com" initials "name surname" password "passWORD1"
    When graphQL request is send
    Then the created user's twoFactorEnabled should be null without errors
