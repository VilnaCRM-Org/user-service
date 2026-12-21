Feature: Passkey management of a signed-in user
  In order to keep control of the ways to sign in to my account
  As a user with passkeys
  I want to start a registration, list and remove my passkeys only after a recent sign-in and the second factor

  Scenario: A registration starts after a recent sign-in
    Given a passkey user "pk-start@test.com" signed up with a software authenticator
    When the signed-in passkey user requests passkey registration options
    Then the response status code should be 200
    And the response should contain "challenge_id"

  Scenario: A registration does not start after a stale sign-in
    Given a passkey user "pk-start-stale@test.com" signed up with a software authenticator
    And the sign-in of the passkey user "pk-start-stale@test.com" is 10 minutes old
    When the signed-in passkey user requests passkey registration options
    Then the response status code should be 403
    And the error message should be "Re-authentication required."
    And the passkey user "pk-start-stale@test.com" should have 1 stored passkeys

  Scenario: The list answers the passkeys of the user without the key or the counter
    Given a passkey user "pk-list@test.com" signed up with a software authenticator
    When the signed-in passkey user registers a new software authenticator labelled "Laptop"
    When the signed-in passkey user lists their passkeys
    Then the response status code should be 200
    And the passkey list should hold 2 passkeys
    And the passkey list should name the label "Laptop"
    And every listed passkey should have an id, a label and a creation date only
    And the response should not contain "publicKey"
    And the response should not contain "signCount"

  Scenario: The list needs a token
    When the signed-in passkey user lists their passkeys
    Then the response status code should be 401

  Scenario: A passkey is removed, audited and announced to the owner
    Given a passkey user "pk-remove@test.com" signed up with a software authenticator
    When the signed-in passkey user registers a new software authenticator labelled "Old phone"
    When the signed-in passkey user "pk-remove@test.com" removes the passkey labelled "Old phone"
    Then the response status code should be 204
    And the passkey user "pk-remove@test.com" should have 1 stored passkeys
    And the queued account notifications should be "user.account.passkey_registered, user.account.passkey_removed"
    And no queued account notification should contain "Old phone"

  Scenario: The last way to sign in of an account without a password stays
    Given a passkey user "pk-last@test.com" signed up with a software authenticator
    When the signed-in passkey user "pk-last@test.com" removes the passkey labelled "Software authenticator"
    Then the response status code should be 409
    And the passkey user "pk-last@test.com" should have 1 stored passkeys

  Scenario: A passkey of another user answers like one that does not exist
    Given a passkey user "pk-owner@test.com" signed up with a software authenticator
    And a passkey user "pk-intruder@test.com" signed up with a software authenticator
    When the signed-in passkey user removes the passkey labelled "Software authenticator" of user "pk-owner@test.com"
    Then the response status code should be 404
    And the passkey user "pk-owner@test.com" should have 1 stored passkeys
    When the signed-in passkey user removes a passkey that does not exist
    Then the response status code should be 404

  Scenario: A stale sign-in cannot remove a passkey
    Given a passkey user "pk-remove-stale@test.com" signed up with a software authenticator
    When the signed-in passkey user registers a new software authenticator labelled "Spare"
    And the sign-in of the passkey user "pk-remove-stale@test.com" is 10 minutes old
    And the signed-in passkey user "pk-remove-stale@test.com" removes the passkey labelled "Spare"
    Then the response status code should be 403
    And the error message should be "Re-authentication required."
    And the passkey user "pk-remove-stale@test.com" should have 2 stored passkeys

  Scenario: An account with two-factor authentication needs the code to remove a passkey
    Given a passkey user "pk-remove-2fa@test.com" signed up with a software authenticator
    And user "pk-remove-2fa@test.com" has 2FA enabled with recovery codes
    When the signed-in passkey user registers a new software authenticator labelled "Spare"
    And the signed-in passkey user "pk-remove-2fa@test.com" removes the passkey labelled "Spare"
    Then the response status code should be 403
    And the error message should be "Two-factor code required."
    When the signed-in passkey user "pk-remove-2fa@test.com" removes the passkey labelled "Spare" with the two-factor code "WRNG-CODE"
    Then the response status code should be 401
    And the error message should be "Invalid two-factor code."
    And the passkey user "pk-remove-2fa@test.com" should have 2 stored passkeys
    When the signed-in passkey user "pk-remove-2fa@test.com" removes the passkey labelled "Spare" with the two-factor code "ABCD-EFGH"
    Then the response status code should be 204
    And the passkey user "pk-remove-2fa@test.com" should have 1 stored passkeys

  Scenario: A registration does not start on an unconfirmed account
    Given a passkey user "pk-unconfirmed@test.com" signed up with a software authenticator
    And user with email "pk-unconfirmed@test.com" is not confirmed
    When the signed-in passkey user requests passkey registration options
    Then the response status code should be 403
    And the error message should be "Confirm your e-mail address before you register a passkey."
    And the passkey user "pk-unconfirmed@test.com" should have 1 stored passkeys
