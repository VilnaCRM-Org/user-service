Feature: Profile changes without the current password
  In order to keep my profile up to date without retyping a password I may not have
  As an authenticated user
  I want to rename myself, request an e-mail change and set a first password with the right proof

  # Rename without password

  Scenario: Renaming through GraphQL needs no password and leaves the password hash untouched
    Given I am authenticated as user "profile-gql-rename@test.com" with id "8be90127-9840-4235-a6da-39b8debfb501"
    And user with id "8be90127-9840-4235-a6da-39b8debfb501" and password "passWORD1" exists
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb501" is remembered
    And requesting to return user's id
    And requesting to additionally return user's initials field
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb501" to new initials "Jonathan" without password
    When graphQL request is send
    Then mutation response user "initials" should be "Jonathan"
    And user with id "8be90127-9840-4235-a6da-39b8debfb501" should have initials "Jonathan"
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb501" should be unchanged

  Scenario: Renaming through REST needs no password and leaves the password hash untouched
    Given I am authenticated as user "profile-rest-rename@test.com" with id "8be90127-9840-4235-a6da-39b8debfb502"
    And user with id "8be90127-9840-4235-a6da-39b8debfb502" and password "passWORD1" exists
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb502" is remembered
    And updating user with initials "Jonathan" only
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb502"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb502" should have initials "Jonathan"
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb502" should be unchanged

  Scenario: A user without a known password can rename through GraphQL
    Given I am authenticated as user "profile-social-rename@test.com" with id "8be90127-9840-4235-a6da-39b8debfb503"
    And user with id "8be90127-9840-4235-a6da-39b8debfb503" exists without a known password
    And requesting to return user's id
    And requesting to additionally return user's initials field
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb503" to new initials "Jonathan" without password
    When graphQL request is send
    Then mutation response user "initials" should be "Jonathan"

  # Password-protected fields still need the current password

  Scenario: Changing the password through GraphQL without the current password is rejected
    Given I am authenticated as user "profile-gql-nopass@test.com" with id "8be90127-9840-4235-a6da-39b8debfb504"
    And user with id "8be90127-9840-4235-a6da-39b8debfb504" and password "passWORD1" exists
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb504" is remembered
    And requesting to return user's id
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb504" to new password "passWORD2" without password
    When graphQL request is send
    Then graphql error message should be "Old password is invalid"
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb504" should be unchanged

  Scenario: Changing the password through REST without the current password is rejected
    Given I am authenticated as user "profile-rest-nopass@test.com" with id "8be90127-9840-4235-a6da-39b8debfb505"
    And user with id "8be90127-9840-4235-a6da-39b8debfb505" and password "passWORD1" exists
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb505" is remembered
    And updating user with newPassword "passWORD2" only
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb505"
    Then the response status code should be 400
    And the error message should be "Old password is invalid"
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb505" should be unchanged

  Scenario: Changing the password with the correct current password still works through GraphQL
    Given I am authenticated as user "profile-gql-change@test.com" with id "8be90127-9840-4235-a6da-39b8debfb506"
    And user with id "8be90127-9840-4235-a6da-39b8debfb506" and password "passWORD1" exists
    And requesting to return user's id
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb506" and password "passWORD1" to new password "passWORD2" with initials "Jonathan"
    When graphQL request is send
    Then mutation response user "id" should be "/api/users/8be90127-9840-4235-a6da-39b8debfb506"
    And the stored password of user with id "8be90127-9840-4235-a6da-39b8debfb506" should be "passWORD2"

  Scenario: An account without a known password cannot change its password through updateUser
    Given I am authenticated as user "profile-social-change@test.com" with id "8be90127-9840-4235-a6da-39b8debfb507"
    And user with id "8be90127-9840-4235-a6da-39b8debfb507" exists without a known password
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb507" is remembered
    And requesting to return user's id
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb507" and password "anything1A" to new password "passWORD2" with initials "Jonathan"
    When graphQL request is send
    Then graphql error message should be "Old password is invalid"
    And user with id "8be90127-9840-4235-a6da-39b8debfb507" should have no known password
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb507" should be unchanged

  # E-mail change needs a recent sign-in, the current password and a confirmation

  Scenario: An e-mail change of an account without a known password with a recent sign-in only becomes pending
    Given I am authenticated as user "profile-gql-email@test.com" with id "8be90127-9840-4235-a6da-39b8debfb510"
    And user with id "8be90127-9840-4235-a6da-39b8debfb510" exists without a known password
    And user with id "8be90127-9840-4235-a6da-39b8debfb510" is confirmed
    And user "profile-gql-email@test.com" has completed high-trust re-auth within 5 minutes
    And requesting to return user's id
    And requesting to additionally return user's email field
    And requesting to additionally return user's pendingEmail field
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb510" to new email "profile-gql-email-new@test.com" without password
    When graphQL request is send
    Then mutation response user "email" should be "profile-gql-email@test.com"
    And mutation response user "pendingEmail" should be "profile-gql-email-new@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb510" should have email "profile-gql-email@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb510" should have pending email "profile-gql-email-new@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb510" should be confirmed
    And an email change request of user with id "8be90127-9840-4235-a6da-39b8debfb510" to "profile-gql-email-new@test.com" should exist

  Scenario: An e-mail change through GraphQL without the current password is rejected and nothing changes
    Given I am authenticated as user "profile-gql-email-nopass@test.com" with id "8be90127-9840-4235-a6da-39b8debfb514"
    And user with id "8be90127-9840-4235-a6da-39b8debfb514" and password "passWORD1" exists
    And user "profile-gql-email-nopass@test.com" has completed high-trust re-auth within 5 minutes
    And requesting to return user's id
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb514" to new email "profile-gql-email-nopass-new@test.com" without password
    When graphQL request is send
    Then graphql error message should be "Old password is invalid"
    And user with id "8be90127-9840-4235-a6da-39b8debfb514" should have no pending email
    And no email change request of user with id "8be90127-9840-4235-a6da-39b8debfb514" should exist

  Scenario: An e-mail change through GraphQL with the current password becomes pending
    Given I am authenticated as user "profile-gql-email-pass@test.com" with id "8be90127-9840-4235-a6da-39b8debfb515"
    And user with id "8be90127-9840-4235-a6da-39b8debfb515" and password "passWORD1" exists
    And user "profile-gql-email-pass@test.com" has completed high-trust re-auth within 5 minutes
    And requesting to return user's id
    And requesting to additionally return user's pendingEmail field
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb515" and password "passWORD1" to new email "profile-gql-email-pass-new@test.com"
    When graphQL request is send
    Then mutation response user "pendingEmail" should be "profile-gql-email-pass-new@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb515" should have pending email "profile-gql-email-pass-new@test.com"

  Scenario: Submitting the current address withdraws a pending e-mail change
    Given I am authenticated as user "profile-gql-withdraw@test.com" with id "8be90127-9840-4235-a6da-39b8debfb560"
    And user with id "8be90127-9840-4235-a6da-39b8debfb560" and password "passWORD1" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb560" has a pending email change to "profile-gql-withdraw-new@test.com" with confirmation token "confirm-token-560" and cancellation token "cancel-token-560"
    And requesting to return user's id
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb560" to new email "profile-gql-withdraw@test.com" without password
    When graphQL request is send
    Then user with id "8be90127-9840-4235-a6da-39b8debfb560" should have no pending email
    And no email change request of user with id "8be90127-9840-4235-a6da-39b8debfb560" should exist

  Scenario: An e-mail change through REST of an account without a known password with a recent sign-in only becomes pending
    Given I am authenticated as user "profile-rest-email@test.com" with id "8be90127-9840-4235-a6da-39b8debfb511"
    And user with id "8be90127-9840-4235-a6da-39b8debfb511" exists without a known password
    And user "profile-rest-email@test.com" has completed high-trust re-auth within 5 minutes
    And updating user with email "profile-rest-email-new@test.com" only
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb511"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb511" should have email "profile-rest-email@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb511" should have pending email "profile-rest-email-new@test.com"

  Scenario: An e-mail change through REST without the current password is rejected and nothing changes
    Given I am authenticated as user "profile-rest-email-nopass@test.com" with id "8be90127-9840-4235-a6da-39b8debfb516"
    And user with id "8be90127-9840-4235-a6da-39b8debfb516" and password "passWORD1" exists
    And user "profile-rest-email-nopass@test.com" has completed high-trust re-auth within 5 minutes
    And updating user with email "profile-rest-email-nopass-new@test.com" only
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb516"
    Then the response status code should be 400
    And the error message should be "Old password is invalid"
    And user with id "8be90127-9840-4235-a6da-39b8debfb516" should have no pending email

  Scenario: An e-mail change through REST with a wrong current password is rejected and nothing changes
    Given I am authenticated as user "profile-rest-email-wrong@test.com" with id "8be90127-9840-4235-a6da-39b8debfb517"
    And user with id "8be90127-9840-4235-a6da-39b8debfb517" and password "passWORD1" exists
    And user "profile-rest-email-wrong@test.com" has completed high-trust re-auth within 5 minutes
    And updating user with email "profile-rest-email-wrong-new@test.com" and oldPassword "notMyPassword1"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb517"
    Then the response status code should be 400
    And user with id "8be90127-9840-4235-a6da-39b8debfb517" should have no pending email

  Scenario: An e-mail change through REST with the current password becomes pending
    Given I am authenticated as user "profile-rest-email-pass@test.com" with id "8be90127-9840-4235-a6da-39b8debfb518"
    And user with id "8be90127-9840-4235-a6da-39b8debfb518" and password "passWORD1" exists
    And user "profile-rest-email-pass@test.com" has completed high-trust re-auth within 5 minutes
    And updating user with email "profile-rest-email-pass-new@test.com" and oldPassword "passWORD1"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb518"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb518" should have pending email "profile-rest-email-pass-new@test.com"

  Scenario: An e-mail change through GraphQL with a stale sign-in is rejected and nothing changes
    Given I am authenticated as user "profile-gql-stale@test.com" with id "8be90127-9840-4235-a6da-39b8debfb512"
    And user with id "8be90127-9840-4235-a6da-39b8debfb512" and password "passWORD1" exists
    And user "profile-gql-stale@test.com" has not completed high-trust re-auth recently
    And requesting to return user's id
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb512" to new email "profile-gql-stale-new@test.com" without password
    When graphQL request is send
    Then the GraphQL response should mention "Re-authentication required."
    And user with id "8be90127-9840-4235-a6da-39b8debfb512" should have email "profile-gql-stale@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb512" should have no pending email
    And no email change request of user with id "8be90127-9840-4235-a6da-39b8debfb512" should exist

  Scenario: An e-mail change through REST with a stale sign-in is rejected and nothing changes
    Given I am authenticated as user "profile-rest-stale@test.com" with id "8be90127-9840-4235-a6da-39b8debfb513"
    And user with id "8be90127-9840-4235-a6da-39b8debfb513" and password "passWORD1" exists
    And user "profile-rest-stale@test.com" has not completed high-trust re-auth recently
    And updating user with email "profile-rest-stale-new@test.com" only
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb513"
    Then the response status code should be 403
    And the response should indicate sudo mode is required
    And user with id "8be90127-9840-4235-a6da-39b8debfb513" should have no pending email

  Scenario: With two-factor authentication on, an e-mail change needs the second factor
    Given I am authenticated as user "profile-gql-2fa@test.com" with id "8be90127-9840-4235-a6da-39b8debfb514"
    And user with id "8be90127-9840-4235-a6da-39b8debfb514" and password "passWORD1" exists
    And user "profile-gql-2fa@test.com" has 2FA enabled with recovery codes
    And requesting to return user's id
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb514" to new email "profile-gql-2fa-new@test.com" without password
    When graphQL request is send
    Then the GraphQL response should mention "Two-factor code required."
    And user with id "8be90127-9840-4235-a6da-39b8debfb514" should have no pending email

  Scenario: With two-factor authentication on, an e-mail change with a valid code becomes pending
    Given I am authenticated as user "profile-gql-2fa-ok@test.com" with id "8be90127-9840-4235-a6da-39b8debfb515"
    And user with id "8be90127-9840-4235-a6da-39b8debfb515" and password "passWORD1" exists
    And user "profile-gql-2fa-ok@test.com" has 2FA enabled with recovery codes
    And requesting to return user's id
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb515" to new email "profile-gql-2fa-ok-new@test.com" with a valid two-factor code
    When graphQL request is send
    Then user with id "8be90127-9840-4235-a6da-39b8debfb515" should have pending email "profile-gql-2fa-ok-new@test.com"

  Scenario: With two-factor authentication on, an e-mail change through REST needs the second factor
    Given I am authenticated as user "profile-rest-2fa@test.com" with id "8be90127-9840-4235-a6da-39b8debfb516"
    And user with id "8be90127-9840-4235-a6da-39b8debfb516" and password "passWORD1" exists
    And user "profile-rest-2fa@test.com" has 2FA enabled with recovery codes
    And updating user with email "profile-rest-2fa-new@test.com" only
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb516"
    Then the response status code should be 403
    And the response should contain "Two-factor code required."

  Scenario: With two-factor authentication on, an e-mail change through REST with a valid code becomes pending
    Given I am authenticated as user "profile-rest-2fa-ok@test.com" with id "8be90127-9840-4235-a6da-39b8debfb517"
    And user with id "8be90127-9840-4235-a6da-39b8debfb517" and password "passWORD1" exists
    And user "profile-rest-2fa-ok@test.com" has 2FA enabled with recovery codes
    And updating user with email "profile-rest-2fa-ok-new@test.com" and a valid two-factor code
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb517"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb517" should have pending email "profile-rest-2fa-ok-new@test.com"

  Scenario: A code that served as the step-up of an e-mail change cannot complete a sign-in
    Given I am authenticated as user "profile-totp-replay@test.com" with id "8be90127-9840-4235-a6da-39b8debfb540"
    And user with id "8be90127-9840-4235-a6da-39b8debfb540" and password "passWORD1" exists
    And user "profile-totp-replay@test.com" has 2FA enabled with recovery codes
    And updating user with email "profile-totp-replay-new@test.com" and the current TOTP code
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb540"
    Then the response status code should be 200
    And signing in with email "profile-totp-replay@test.com" and password "passWORD1"
    When POST request is send to "/api/signin"
    Then the response status code should be 200
    And the response should contain "pending_session_id"
    And completing 2FA with stored pending session and secret "JBSWY3DPEHPK3PXP"
    When POST request is send to "/api/signin/2fa"
    Then the response status code should be 401

  # The switch happens only after the new address is confirmed

  Scenario: Confirming the new address switches the account and confirms it
    Given I am authenticated as user "profile-confirm@test.com" with id "8be90127-9840-4235-a6da-39b8debfb520"
    And user with id "8be90127-9840-4235-a6da-39b8debfb520" and password "passWORD1" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb520" has a pending email change to "profile-confirm-new@test.com" with confirmation token "confirm-token-520" and cancellation token "cancel-token-520"
    And confirming email change with token "confirm-token-520" via graphQL
    When graphQL request is send
    Then user with id "8be90127-9840-4235-a6da-39b8debfb520" should have email "profile-confirm-new@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb520" should be confirmed
    And user with id "8be90127-9840-4235-a6da-39b8debfb520" should have no pending email
    And no email change request of user with id "8be90127-9840-4235-a6da-39b8debfb520" should exist

  Scenario: Confirming the new address revokes every existing session and refresh token
    Given user with id "8be90127-9840-4235-a6da-39b8debfb525" and password "passWORD1" exists
    And user "8be90127-9840-4235-a6da-39b8debfb525" has 2 active sessions with refresh tokens
    And I am authenticated on session 1 for user "8be90127-9840-4235-a6da-39b8debfb525"
    And user with id "8be90127-9840-4235-a6da-39b8debfb525" has a pending email change to "profile-revoke-new@test.com" with confirmation token "confirm-token-525" and cancellation token "cancel-token-525"
    And confirming email change with token "confirm-token-525" via graphQL
    When graphQL request is send
    Then user with id "8be90127-9840-4235-a6da-39b8debfb525" should have email "profile-revoke-new@test.com"
    And all 2 sessions should be revoked
    And session 1 refresh tokens should be revoked
    And session 2 refresh tokens should be revoked
    When I attempt to use the revoked session's access token
    Then the response status code should be 401
    When I attempt to use the revoked session's refresh token
    Then the response status code should be 401

  Scenario: Until the new address is confirmed the account keeps its old address
    Given I am authenticated as user "profile-pending@test.com" with id "8be90127-9840-4235-a6da-39b8debfb521"
    And user with id "8be90127-9840-4235-a6da-39b8debfb521" and password "passWORD1" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb521" has a pending email change to "profile-pending-new@test.com" with confirmation token "confirm-token-521" and cancellation token "cancel-token-521"
    And requesting password reset for "profile-pending-new@test.com" via graphQL
    When graphQL request is send
    Then user with id "8be90127-9840-4235-a6da-39b8debfb521" should have email "profile-pending@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb521" should have pending email "profile-pending-new@test.com"

  # Issue #477: a registration token must never carry a pending address

  Scenario: Replaying the registration token over REST does not apply a pending e-mail change
    Given I am authenticated as user "profile-replay-541@test.com" with id "8be90127-9840-4235-a6da-39b8debfb541"
    And user with id "8be90127-9840-4235-a6da-39b8debfb541" has confirmation token "registration-token-541"
    And user with id "8be90127-9840-4235-a6da-39b8debfb541" has a pending email change to "victim-541@corp.com" with confirmation token "confirm-token-541" and cancellation token "cancel-token-541"
    And confirming user with token "registration-token-541"
    When PATCH request is send to "/api/users/confirm"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb541" should be confirmed
    And user with id "8be90127-9840-4235-a6da-39b8debfb541" should have email "profile-replay-541@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb541" should have pending email "victim-541@corp.com"
    And an email change request of user with id "8be90127-9840-4235-a6da-39b8debfb541" to "victim-541@corp.com" should exist

  Scenario: Replaying the registration token over GraphQL does not apply a pending e-mail change
    Given I am authenticated as user "profile-replay-542@test.com" with id "8be90127-9840-4235-a6da-39b8debfb542"
    And user with id "8be90127-9840-4235-a6da-39b8debfb542" has confirmation token "registration-token-542"
    And user with id "8be90127-9840-4235-a6da-39b8debfb542" has a pending email change to "victim-542@corp.com" with confirmation token "confirm-token-542" and cancellation token "cancel-token-542"
    And requesting to return user's id and email
    And confirming user with token "registration-token-542" via graphQl
    When graphQL request is send
    Then user with id "8be90127-9840-4235-a6da-39b8debfb542" should be confirmed
    And user with id "8be90127-9840-4235-a6da-39b8debfb542" should have email "profile-replay-542@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb542" should have pending email "victim-542@corp.com"
    And an email change request of user with id "8be90127-9840-4235-a6da-39b8debfb542" to "victim-542@corp.com" should exist

  Scenario: The pending address cannot sign in before it is confirmed
    Given I am authenticated as user "profile-signin-gate@test.com" with id "8be90127-9840-4235-a6da-39b8debfb524"
    And user with id "8be90127-9840-4235-a6da-39b8debfb524" and password "passWORD1" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb524" has a pending email change to "profile-signin-gate-new@test.com" with confirmation token "confirm-token-524" and cancellation token "cancel-token-524"
    And signing in with email "profile-signin-gate-new@test.com" and password "passWORD1"
    When POST request is send to "/api/signin"
    Then the response status code should be 401
    And the error message should be "Invalid credentials."
    And signing in with email "profile-signin-gate@test.com" and password "passWORD1"
    When POST request is send to "/api/signin"
    Then the response status code should be 200
    And the response should contain "access_token"

  Scenario: Cancelling through the link sent to the old address leaves the account unchanged
    Given I am authenticated as user "profile-cancel@test.com" with id "8be90127-9840-4235-a6da-39b8debfb522"
    And user with id "8be90127-9840-4235-a6da-39b8debfb522" and password "passWORD1" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb522" is confirmed
    And user with id "8be90127-9840-4235-a6da-39b8debfb522" has a pending email change to "profile-cancel-new@test.com" with confirmation token "confirm-token-522" and cancellation token "cancel-token-522"
    And cancelling email change with token "cancel-token-522" via graphQL
    When graphQL request is send
    Then user with id "8be90127-9840-4235-a6da-39b8debfb522" should have email "profile-cancel@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb522" should have no pending email
    And user with id "8be90127-9840-4235-a6da-39b8debfb522" should be confirmed
    And no email change request of user with id "8be90127-9840-4235-a6da-39b8debfb522" should exist

  Scenario: The confirmation token cannot be used to cancel and the cancellation token cannot confirm
    Given I am authenticated as user "profile-swap@test.com" with id "8be90127-9840-4235-a6da-39b8debfb523"
    And user with id "8be90127-9840-4235-a6da-39b8debfb523" and password "passWORD1" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb523" has a pending email change to "profile-swap-new@test.com" with confirmation token "confirm-token-523" and cancellation token "cancel-token-523"
    And confirming email change with token "cancel-token-523" via graphQL
    When graphQL request is send
    Then the response should contain a GraphQL error
    And user with id "8be90127-9840-4235-a6da-39b8debfb523" should have email "profile-swap@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb523" should have pending email "profile-swap-new@test.com"

  Scenario: Confirming with an unknown token fails
    Given I am authenticated as user "profile-unknown-token@test.com"
    And confirming email change with token "no-such-token" via graphQL
    When graphQL request is send
    Then the graphql error code should be "EMAIL_CHANGE_TOKEN_NOT_FOUND"
    And the graphql error status should be 404
    And graphql error message should be "Email change token not found"

  # hasPassword and the first password of a social-only account

  Scenario: An account created with createUser reports a known password
    Given I am authenticated as user "profile-has-password-admin@test.com"
    And requesting to return user's id
    And requesting to additionally return user's hasPassword field
    And creating user with email "profile-has-password@test.com" initials "name surname" password "passWORD1"
    When graphQL request is send
    Then mutation response user "hasPassword" should be "true"

  Scenario: An account without a known password reports it to its owner
    Given I am authenticated as user "profile-has-password-social@test.com" with id "8be90127-9840-4235-a6da-39b8debfb530"
    And user with id "8be90127-9840-4235-a6da-39b8debfb530" exists without a known password
    And requesting to return user's id
    And requesting to additionally return user's hasPassword field
    And getting user with id "8be90127-9840-4235-a6da-39b8debfb530"
    When graphQL request is send
    Then query response user "hasPassword" should be "false"

  Scenario: A social-only account sets a password once and can then sign in with it
    Given I am authenticated as user "profile-set-password@test.com" with id "8be90127-9840-4235-a6da-39b8debfb531"
    And user with id "8be90127-9840-4235-a6da-39b8debfb531" exists without a known password
    And user "profile-set-password@test.com" has completed high-trust re-auth within 5 minutes
    And requesting to return user's id
    And requesting to additionally return user's hasPassword field
    And setting password "Chosen1pass" for user with id "8be90127-9840-4235-a6da-39b8debfb531"
    When graphQL request is send
    Then mutation response user "hasPassword" should be "true"
    And user with id "8be90127-9840-4235-a6da-39b8debfb531" should have a known password
    And the stored password of user with id "8be90127-9840-4235-a6da-39b8debfb531" should be "Chosen1pass"
    Given signing in with email "profile-set-password@test.com" and password "Chosen1pass"
    When POST request is send to "/api/signin"
    Then the response status code should be 200

  Scenario: Setting a password a second time is rejected
    Given I am authenticated as user "profile-set-twice@test.com" with id "8be90127-9840-4235-a6da-39b8debfb532"
    And user with id "8be90127-9840-4235-a6da-39b8debfb532" exists without a known password
    And user "profile-set-twice@test.com" has completed high-trust re-auth within 5 minutes
    And requesting to return user's id
    And setting password "Chosen1pass" for user with id "8be90127-9840-4235-a6da-39b8debfb532"
    And graphQL request is send
    And setting password "Another1pass" for user with id "8be90127-9840-4235-a6da-39b8debfb532"
    When graphQL request is send
    Then the graphql error code should be "PASSWORD_ALREADY_SET"
    And the graphql error status should be 409
    And graphql error message should be "A password is already set for this account"
    And the stored password of user with id "8be90127-9840-4235-a6da-39b8debfb532" should be "Chosen1pass"

  Scenario: An account with a known password cannot use setPasswordUser
    Given I am authenticated as user "profile-set-known@test.com" with id "8be90127-9840-4235-a6da-39b8debfb533"
    And user with id "8be90127-9840-4235-a6da-39b8debfb533" and password "passWORD1" exists
    And user "profile-set-known@test.com" has completed high-trust re-auth within 5 minutes
    And requesting to return user's id
    And setting password "Chosen1pass" for user with id "8be90127-9840-4235-a6da-39b8debfb533"
    When graphQL request is send
    Then the graphql error code should be "PASSWORD_ALREADY_SET"
    And the graphql error status should be 409
    And graphql error message should be "A password is already set for this account"
    And the stored password of user with id "8be90127-9840-4235-a6da-39b8debfb533" should be "passWORD1"

  Scenario: Setting a first password with a stale sign-in is rejected
    Given I am authenticated as user "profile-set-stale@test.com" with id "8be90127-9840-4235-a6da-39b8debfb534"
    And user with id "8be90127-9840-4235-a6da-39b8debfb534" exists without a known password
    And user "profile-set-stale@test.com" has not completed high-trust re-auth recently
    And requesting to return user's id
    And setting password "Chosen1pass" for user with id "8be90127-9840-4235-a6da-39b8debfb534"
    When graphQL request is send
    Then the GraphQL response should mention "Re-authentication required."
    And user with id "8be90127-9840-4235-a6da-39b8debfb534" should have no known password

  Scenario: Setting a first password with two-factor authentication on needs the second factor
    Given I am authenticated as user "profile-set-2fa@test.com" with id "8be90127-9840-4235-a6da-39b8debfb535"
    And user with id "8be90127-9840-4235-a6da-39b8debfb535" exists without a known password
    And user "profile-set-2fa@test.com" has 2FA enabled with recovery codes
    And requesting to return user's id
    And setting password "Chosen1pass" for user with id "8be90127-9840-4235-a6da-39b8debfb535"
    When graphQL request is send
    Then the GraphQL response should mention "Two-factor code required."
    And user with id "8be90127-9840-4235-a6da-39b8debfb535" should have no known password

  Scenario: Setting a first password with two-factor authentication on and a valid code works
    Given I am authenticated as user "profile-set-2fa-ok@test.com" with id "8be90127-9840-4235-a6da-39b8debfb536"
    And user with id "8be90127-9840-4235-a6da-39b8debfb536" exists without a known password
    And user "profile-set-2fa-ok@test.com" has 2FA enabled with recovery codes
    And requesting to return user's id
    And setting password "Chosen1pass" for user with id "8be90127-9840-4235-a6da-39b8debfb536" with a valid two-factor code
    When graphQL request is send
    Then user with id "8be90127-9840-4235-a6da-39b8debfb536" should have a known password

  Scenario: A password that breaks the rules cannot be set
    Given I am authenticated as user "profile-set-weak@test.com" with id "8be90127-9840-4235-a6da-39b8debfb537"
    And user with id "8be90127-9840-4235-a6da-39b8debfb537" exists without a known password
    And user "profile-set-weak@test.com" has completed high-trust re-auth within 5 minutes
    And requesting to return user's id
    And setting password "password1" for user with id "8be90127-9840-4235-a6da-39b8debfb537"
    When graphQL request is send
    Then graphql error message should be "newPassword: Password must contain at least one uppercase letter"
    And user with id "8be90127-9840-4235-a6da-39b8debfb537" should have no known password

  # Owner only

  Scenario: Another user cannot set the password of an account
    Given I am authenticated as user "profile-set-attacker@test.com" with id "8be90127-9840-4235-a6da-39b8debfb538"
    And user with id "8be90127-9840-4235-a6da-39b8debfb539" exists without a known password
    When I execute GraphQL mutation setPasswordUser for user "8be90127-9840-4235-a6da-39b8debfb539"
    Then the GraphQL response should contain an authorization error
    And user with id "8be90127-9840-4235-a6da-39b8debfb539" should have no known password

  Scenario: A caller without a token cannot set the password of an account
    Given user with id "8be90127-9840-4235-a6da-39b8debfb540" exists without a known password
    When I execute GraphQL mutation setPasswordUser for user "8be90127-9840-4235-a6da-39b8debfb540"
    Then the GraphQL response should contain an authorization error
    And user with id "8be90127-9840-4235-a6da-39b8debfb540" should have no known password
