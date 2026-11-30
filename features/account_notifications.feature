Feature: Account notification events for notification-service
  In order to see my account changes in the notification bell
  As the owner of an account
  I need every change to my account queued for notification-service, without secrets

  Scenario: Requesting an e-mail change and updating the name and password queues one notification per completed change
    Given I am authenticated as user "notify-rest@test.com" with id "8be90127-9840-4235-a6da-39b8debfb301"
    And user with id "8be90127-9840-4235-a6da-39b8debfb301" and password "passWORD1" exists
    And updating user with email "notify-rest-new@test.com", initials "Brand New", oldPassword "passWORD1", newPassword "newPASSWORD2"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb301"
    Then the response status code should be 200
    And the queued account notifications should be "user.account.name_changed, user.account.password_changed"
    And every queued account notification should be addressed to user "8be90127-9840-4235-a6da-39b8debfb301"
    And no queued account notification should contain "notify-rest-new@test.com"
    And no queued account notification should contain "newPASSWORD2"
    And no queued account notification should contain "Brand New"

  Scenario: Confirming a password reset queues one password reset notification without secrets
    Given user with email "notify-reset@test.com" exists
    And password reset token exists for user "notify-reset@test.com"
    And confirming password reset with valid token and password "resetPASSWORD3"
    When POST request is send to "/api/reset-password/confirm"
    Then the response status code should be 204
    And exactly one "user.account.password_reset" account notification should be queued
    And no queued account notification should contain "notify-reset@test.com"
    And no queued account notification should contain "resetPASSWORD3"

  Scenario: Updating a user without any change queues no notification
    Given I am authenticated as user "notify-rest2@test.com" with id "8be90127-9840-4235-a6da-39b8debfb302"
    And user with id "8be90127-9840-4235-a6da-39b8debfb302" and password "passWORD1" exists
    And updating user with oldPassword "passWORD1"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb302"
    Then the response status code should be 200
    And no account notification should be queued

  Scenario: Updating the e-mail through GraphQL queues one e-mail notification without the address
    Given I am authenticated as user "notify-gql@test.com" with id "8be90127-9840-4235-a6da-39b8debfb303"
    And requesting to return user's id and email
    And user with id "8be90127-9840-4235-a6da-39b8debfb303" and password "passWORD1" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb303" and password "passWORD1" to new email "notify-gql-new@test.com"
    When graphQL request is send
    Then mutation response should return requested fields
    And exactly one "user.account.email_changed" account notification should be queued
    And every queued account notification should be addressed to user "8be90127-9840-4235-a6da-39b8debfb303"
    And no queued account notification should contain "notify-gql-new@test.com"
