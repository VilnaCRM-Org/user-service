Feature: Social identity linking
  In order to sign in with more than one method
  As a signed-in user
  I want to link, list and unlink social sign-in providers

  # Start a link (REST), finish it in the OAuth callback

  Scenario: A signed-in user links a provider whose e-mail differs from the account's
    Given user with email "link-owner@test.com" and password "passWORD1" exists
    And user with email "link-owner@test.com" is confirmed
    And I am authenticated as user "link-owner@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then the response status code should be 200
    And the response should contain "authorization_url"
    And I store the OAuth state from the authorization URL as "link_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "link_cookie"
    When I complete social OAuth for provider "github" with code "link-different-email" using stored state "link_state" and cookie "link_cookie"
    Then the response status code should be 302
    And the response should redirect to the frontend with social link result "linked"
    And the response should not carry any token or session cookie
    And user "link-owner@test.com" should have a linked "github" identity
    And the "github" account "link-different-email" should belong to user "link-owner@test.com"
    And a social identity linked event should have been published for user "link-owner@test.com" and provider "github"

  Scenario Outline: Facebook and X link by provider account id, they never vouch for the e-mail
    Given user with email "link-<provider>@test.com" and password "passWORD1" exists
    And user with email "link-<provider>@test.com" is confirmed
    And I am authenticated as user "link-<provider>@test.com"
    When POST request is send to "/api/social-identities/<provider>/link"
    Then the response status code should be 200
    And I store the OAuth state from the authorization URL as "<provider>_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "<provider>_cookie"
    When I complete social OAuth for provider "<provider>" with code "link-<provider>-account" using stored state "<provider>_state" and cookie "<provider>_cookie"
    Then the response should redirect to the frontend with social link result "linked" for provider "<provider>"
    And the response should not carry any token or session cookie
    And user "link-<provider>@test.com" should have a linked "<provider>" identity
    And a social identity linked event should have been published for user "link-<provider>@test.com" and provider "<provider>"

    Examples:
      | provider |
      | facebook |
      | twitter  |

  Scenario: After linking, signing in with that provider opens the same account and creates no second user
    Given user with email "link-signin@test.com" and password "passWORD1" exists
    And I am authenticated as user "link-signin@test.com"
    And the "github" account "link-then-signin" is linked to user "link-signin@test.com"
    When GET request is send to "/api/auth/social/github"
    Then the response status code should be 302
    And I store the OAuth state from the redirect location as "signin_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "signin_cookie"
    When I complete social OAuth for provider "github" with code "link-then-signin" using stored state "signin_state" and cookie "signin_cookie"
    Then the response status code should be 200
    And the response should contain "access_token"
    And no user should exist with email "github-link-then-signin@oauth.example.test"
    And user "link-signin@test.com" should have 1 linked social identities

  Scenario: Linking a provider account that belongs to another user fails and changes nothing
    Given user with email "link-taken-owner@test.com" and password "passWORD1" exists
    And user with email "link-taken-owner@test.com" is confirmed
    And the "github" account "link-taken" is linked to user "link-taken-owner@test.com"
    And user with email "link-taken-intruder@test.com" and password "passWORD1" exists
    And user with email "link-taken-intruder@test.com" is confirmed
    And I am authenticated as user "link-taken-intruder@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then the response status code should be 200
    And I store the OAuth state from the authorization URL as "taken_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "taken_cookie"
    When I complete social OAuth for provider "github" with code "link-taken" using stored state "taken_state" and cookie "taken_cookie"
    Then the response should redirect to the frontend with social link result "provider_account_already_linked"
    And user "link-taken-intruder@test.com" should not have a linked "github" identity
    And the "github" account "link-taken" should belong to user "link-taken-owner@test.com"
    And no social identity linked event should have been published

  Scenario: Linking a second account of a provider the user already has fails
    Given user with email "link-twice@test.com" and password "passWORD1" exists
    And user with email "link-twice@test.com" is confirmed
    And the "github" account "link-twice-first" is linked to user "link-twice@test.com"
    And I am authenticated as user "link-twice@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then the response status code should be 409
    And the response should contain "provider_already_linked"
    And user "link-twice@test.com" should have 1 linked social identities

  Scenario: A link that races with another link of the same provider is refused at the callback
    Given user with email "link-race@test.com" and password "passWORD1" exists
    And user with email "link-race@test.com" is confirmed
    And I am authenticated as user "link-race@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then I store the OAuth state from the authorization URL as "race_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "race_cookie"
    And the "github" account "link-race-first" is linked to user "link-race@test.com"
    When I complete social OAuth for provider "github" with code "link-race-second" using stored state "race_state" and cookie "race_cookie"
    Then the response should redirect to the frontend with social link result "provider_already_linked"
    And user "link-race@test.com" should have 1 linked social identities

  Scenario: An unconfirmed account cannot start a link
    Given user with email "link-unconfirmed@test.com" and password "passWORD1" exists
    And I am authenticated as user "link-unconfirmed@test.com"
    And user with email "link-unconfirmed@test.com" is not confirmed
    When POST request is send to "/api/social-identities/github/link"
    Then the response status code should be 403
    And the response should contain "account_unconfirmed"
    And user "link-unconfirmed@test.com" should not have a linked "github" identity

  Scenario: A link whose account is not confirmed at the callback is refused and links nothing
    Given user with email "link-unconfirmed-late@test.com" and password "passWORD1" exists
    And user with email "link-unconfirmed-late@test.com" is confirmed
    And I am authenticated as user "link-unconfirmed-late@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then the response status code should be 200
    And I store the OAuth state from the authorization URL as "late_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "late_cookie"
    Given user with email "link-unconfirmed-late@test.com" is not confirmed
    When I complete social OAuth for provider "github" with code "link-unconfirmed-late" using stored state "late_state" and cookie "late_cookie"
    Then the response should redirect to the frontend with social link result "account_unconfirmed"
    And user "link-unconfirmed-late@test.com" should not have a linked "github" identity
    And no social identity linked event should have been published

  Scenario: Starting a link requires a signed-in user
    When POST request is send to "/api/social-identities/github/link"
    Then the response status code should be 401

  Scenario: Starting a link with an invalid token is rejected
    Given I have an invalid Bearer token
    When POST request is send to "/api/social-identities/github/link"
    Then the response status code should be 401

  Scenario: Starting a link requires a recent sign-in
    Given user with email "link-stale@test.com" and password "passWORD1" exists
    And user with email "link-stale@test.com" is confirmed
    And I am authenticated as user "link-stale@test.com"
    And user "link-stale@test.com" has not completed high-trust re-auth recently
    When POST request is send to "/api/social-identities/github/link"
    Then the response status code should be 403
    And the response should indicate sudo mode is required

  Scenario: With two-factor authentication on, starting a link needs the second factor
    Given user with email "link-2fa@test.com" and password "passWORD1" exists
    And user with email "link-2fa@test.com" is confirmed
    And user "link-2fa@test.com" has 2FA enabled with recovery codes
    And I am authenticated as user "link-2fa@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then the response status code should be 403
    And the response should contain "Two-factor code required"

  Scenario: A link is refused when the session that started it was signed out before the callback
    Given user with email "link-signout@test.com" and password "passWORD1" exists
    And user with email "link-signout@test.com" is confirmed
    And I am authenticated as user "link-signout@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then I store the OAuth state from the authorization URL as "signout_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "signout_cookie"
    When POST request is send to "/api/signout"
    Then the response status code should be 204
    When I complete social OAuth for provider "github" with code "link-signout" using stored state "signout_state" and cookie "signout_cookie"
    Then the response should redirect to the frontend with social link result "link_session_ended"
    And user "link-signout@test.com" should not have a linked "github" identity
    And no social identity linked event should have been published

  Scenario: An account without a verified e-mail is linked by provider account id
    Given user with email "link-unverified@test.com" and password "passWORD1" exists
    And user with email "link-unverified@test.com" is confirmed
    And I am authenticated as user "link-unverified@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then I store the OAuth state from the authorization URL as "unverified_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "unverified_cookie"
    When I complete social OAuth for provider "github" with code "unverified-email" using stored state "unverified_state" and cookie "unverified_cookie"
    Then the response should redirect to the frontend with social link result "linked"
    And user "link-unverified@test.com" should have a linked "github" identity
    And a social identity linked event should have been published for user "link-unverified@test.com" and provider "github"

  Scenario: Starting a link for an unsupported provider is rejected
    Given user with email "link-unsupported@test.com" and password "passWORD1" exists
    And user with email "link-unsupported@test.com" is confirmed
    And I am authenticated as user "link-unsupported@test.com"
    When POST request is send to "/api/social-identities/myspace/link"
    Then the response status code should be 400
    And the response should contain "unsupported_provider"

  Scenario: The link flow is bound to the browser that started it
    Given user with email "link-csrf@test.com" and password "passWORD1" exists
    And user with email "link-csrf@test.com" is confirmed
    And I am authenticated as user "link-csrf@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then I store the OAuth state from the authorization URL as "csrf_state"
    And I store the literal "another-browsers-binding" as "csrf_cookie"
    When I complete social OAuth for provider "github" with code "link-csrf" using stored state "csrf_state" and cookie "csrf_cookie"
    Then the response status code should be 422
    And the response should contain "invalid_state"
    And user "link-csrf@test.com" should not have a linked "github" identity

  Scenario: A consumed link flow cannot be replayed
    Given user with email "link-replay@test.com" and password "passWORD1" exists
    And user with email "link-replay@test.com" is confirmed
    And I am authenticated as user "link-replay@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then I store the OAuth state from the authorization URL as "replay_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "replay_cookie"
    When I complete social OAuth for provider "github" with code "link-replay" using stored state "replay_state" and cookie "replay_cookie"
    Then the response should redirect to the frontend with social link result "linked"
    When I complete social OAuth for provider "github" with code "link-replay-again" using stored state "replay_state" and cookie "replay_cookie"
    Then the response status code should be 422
    And the response should contain "invalid_state"
    And user "link-replay@test.com" should have 1 linked social identities

  Scenario: A provider failure during a link flow redirects with a result code
    Given user with email "link-provider-error@test.com" and password "passWORD1" exists
    And user with email "link-provider-error@test.com" is confirmed
    And I am authenticated as user "link-provider-error@test.com"
    When POST request is send to "/api/social-identities/github/link"
    Then I store the OAuth state from the authorization URL as "error_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "error_cookie"
    When I complete social OAuth for provider "github" with code "provider-error" using stored state "error_state" and cookie "error_cookie"
    Then the response should redirect to the frontend with social link result "provider_unavailable"
    And user "link-provider-error@test.com" should not have a linked "github" identity
    And the response should not carry any token or session cookie

  Scenario: Social link start rate limit is enforced per user
    Given user with email "link-rate@test.com" and password "passWORD1" exists
    And user with email "link-rate@test.com" is confirmed
    And I am authenticated as user "link-rate@test.com"
    And 5 social link start requests have been sent within 1 minute
    When POST request is send to "/api/social-identities/github/link"
    Then the response status code should be 429

  # List (GraphQL)

  Scenario: The owner lists exactly the linked providers without provider account ids
    Given user with email "list-owner@test.com" and password "passWORD1" exists
    And the "github" account "list-github" is linked to user "list-owner@test.com"
    And the "google" account "list-google" is linked to user "list-owner@test.com"
    And user with email "list-other@test.com" and password "passWORD1" exists
    And the "facebook" account "list-other-facebook" is linked to user "list-other@test.com"
    And I am authenticated as user "list-owner@test.com"
    When I query my linked social identities through GraphQL
    Then the response status code should be 200
    And the GraphQL social identities should be exactly "github,google"
    And every listed social identity should expose when it was linked and last used
    And the GraphQL response body should not contain "list-github-id"
    And the GraphQL response body should not contain "list-other-facebook"

  Scenario: A user without linked providers gets an empty list
    Given user with email "list-empty@test.com" and password "passWORD1" exists
    And I am authenticated as user "list-empty@test.com"
    When I query my linked social identities through GraphQL
    Then the GraphQL social identities should be exactly ""

  Scenario: Another user cannot read someone else's linked providers
    Given user with email "list-private-owner@test.com" and password "passWORD1" exists
    And the "github" account "list-private" is linked to user "list-private-owner@test.com"
    And user with email "list-private-other@test.com" and password "passWORD1" exists
    And I am authenticated as user "list-private-other@test.com"
    When I query my linked social identities through GraphQL
    Then the GraphQL social identities should be exactly ""
    And the GraphQL response body should not contain "github"

  Scenario: Another user cannot read someone else's linked provider by id
    Given user with email "item-private-owner@test.com" and password "passWORD1" exists
    And the "github" account "item-private" is linked to user "item-private-owner@test.com"
    And user with email "item-private-other@test.com" and password "passWORD1" exists
    And I am authenticated as user "item-private-other@test.com"
    When I query the social identity with id "github" through GraphQL
    Then the GraphQL social identity should be null
    And the GraphQL response body should not contain "lastUsedAt"

  Scenario: The owner reads their own linked provider by id
    Given user with email "item-owner@test.com" and password "passWORD1" exists
    And the "github" account "item-owner" is linked to user "item-owner@test.com"
    And I am authenticated as user "item-owner@test.com"
    When I query the social identity with id "github" through GraphQL
    Then the GraphQL social identity provider should be "github"

  Scenario: The social identity IRI is not a REST endpoint, not even for a signed-in user
    Given user with email "iri-probe@test.com" and password "passWORD1" exists
    And I am authenticated as user "iri-probe@test.com"
    When GET request is send to "/api/social_identities/github"
    Then the response status code should be 404

  Scenario: Reading a linked provider by id requires a token
    When I query the social identity with id "github" through GraphQL
    Then the GraphQL response should contain an authorization error

  Scenario: Listing linked providers requires a token
    When I query my linked social identities through GraphQL
    Then the GraphQL response should contain an authorization error

  # Unlink (GraphQL)

  Scenario: Unlinking removes the identity and publishes an event
    Given user with email "unlink-ok@test.com" and password "passWORD1" exists
    And the "github" account "unlink-ok" is linked to user "unlink-ok@test.com"
    And I am authenticated as user "unlink-ok@test.com"
    When I unlink the "github" social identity through GraphQL
    Then the response status code should be 200
    And the GraphQL auth response should indicate success
    And user "unlink-ok@test.com" should not have a linked "github" identity
    And a social identity unlinked event should have been published for user "unlink-ok@test.com" and provider "github"

  Scenario: The next sign-in does not silently re-attach an unlinked provider
    Given user with email "github-unlink-resignin@oauth.example.test" and password "passWORD1" exists
    And user with email "github-unlink-resignin@oauth.example.test" is confirmed
    And the "github" account "unlink-resignin" is linked to user "github-unlink-resignin@oauth.example.test"
    And I am authenticated as user "github-unlink-resignin@oauth.example.test"
    When I unlink the "github" social identity through GraphQL
    Then the GraphQL auth response should indicate success
    When GET request is send to "/api/auth/social/github"
    Then I store the OAuth state from the redirect location as "resignin_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "resignin_cookie"
    When I complete social OAuth for provider "github" with code "unlink-resignin" using stored state "resignin_state" and cookie "resignin_cookie"
    Then the response status code should be 409
    And the response should contain "social_identity_unlinked"
    And user "github-unlink-resignin@oauth.example.test" should not have a linked "github" identity

  Scenario: A password reset unlinks the provider accounts, which do not sign in as the account afterwards
    Given user with email "github-reset-linked@oauth.example.test" and password "passWORD1" exists
    And user with email "github-reset-linked@oauth.example.test" is confirmed
    And the "github" account "reset-linked" is linked to user "github-reset-linked@oauth.example.test"
    And password reset token exists for user "github-reset-linked@oauth.example.test"
    And confirming password reset with valid token and password "newPassWORD1"
    When POST request is send to "/api/reset-password/confirm"
    Then the response status code should be 204
    And user "github-reset-linked@oauth.example.test" should not have a linked "github" identity
    And a social identity unlinked event should have been published for user "github-reset-linked@oauth.example.test" and provider "github"
    When GET request is send to "/api/auth/social/github"
    Then I store the OAuth state from the redirect location as "reset_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "reset_cookie"
    When I complete social OAuth for provider "github" with code "reset-linked" using stored state "reset_state" and cookie "reset_cookie"
    Then the response status code should be 409
    And the response should contain "social_identity_unlinked"
    And the response should not carry any token or session cookie
    And user "github-reset-linked@oauth.example.test" should not have a linked "github" identity

  Scenario: A sign-in never links a provider to an unconfirmed account that shares its e-mail
    Given user with email "github-prehijack@oauth.example.test" and password "attackerPASS1" exists
    When GET request is send to "/api/auth/social/github"
    Then the response status code should be 302
    And I store the OAuth state from the redirect location as "prehijack_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "prehijack_cookie"
    When I complete social OAuth for provider "github" with code "prehijack" using stored state "prehijack_state" and cookie "prehijack_cookie"
    Then the response status code should be 409
    And the response should contain "unconfirmed_account_link"
    And the response should not carry any token or session cookie
    And user "github-prehijack@oauth.example.test" should still be unconfirmed
    And user "github-prehijack@oauth.example.test" should not have a linked "github" identity
    And user "github-prehijack@oauth.example.test" should have 0 linked social identities
    And no social identity linked event should have been published

  Scenario: An unlinked provider can be linked again explicitly
    Given user with email "relink@test.com" and password "passWORD1" exists
    And user with email "relink@test.com" is confirmed
    And the "github" account "relink" is linked to user "relink@test.com"
    And I am authenticated as user "relink@test.com"
    When I unlink the "github" social identity through GraphQL
    Then the GraphQL auth response should indicate success
    When POST request is send to "/api/social-identities/github/link"
    Then I store the OAuth state from the authorization URL as "relink_state"
    And I store the "__Host-oauth_flow_binding" cookie from the response as "relink_cookie"
    When I complete social OAuth for provider "github" with code "relink" using stored state "relink_state" and cookie "relink_cookie"
    Then the response should redirect to the frontend with social link result "linked"
    And the "github" account "relink" should belong to user "relink@test.com"

  Scenario: The last way to sign in is protected for an account without a known password
    Given user with email "unlink-last@test.com" and password "passWORD1" exists
    And the "github" account "unlink-last" is linked to user "unlink-last@test.com"
    And I am authenticated as user "unlink-last@test.com"
    And user "unlink-last@test.com" has no known password
    When I unlink the "github" social identity through GraphQL
    Then graphql error message should be "The last way to sign in cannot be removed. Set a password or link another provider first."
    And the graphql error code should be "LAST_SIGN_IN_METHOD"
    And the graphql error status should be "409"
    And user "unlink-last@test.com" should have a linked "github" identity
    And no social identity unlinked event should have been published

  Scenario: A provider can be unlinked when another provider remains
    Given user with email "unlink-two@test.com" and password "passWORD1" exists
    And the "github" account "unlink-two-github" is linked to user "unlink-two@test.com"
    And the "google" account "unlink-two-google" is linked to user "unlink-two@test.com"
    And I am authenticated as user "unlink-two@test.com"
    And user "unlink-two@test.com" has no known password
    When I unlink the "github" social identity through GraphQL
    Then the GraphQL auth response should indicate success
    And user "unlink-two@test.com" should have 1 linked social identities
    And user "unlink-two@test.com" should have a linked "google" identity

  Scenario: The only provider can be unlinked when the user has a known password
    Given user with email "unlink-password@test.com" and password "passWORD1" exists
    And the "github" account "unlink-password" is linked to user "unlink-password@test.com"
    And I am authenticated as user "unlink-password@test.com"
    When I unlink the "github" social identity through GraphQL
    Then the GraphQL auth response should indicate success
    And user "unlink-password@test.com" should have 0 linked social identities

  Scenario: Unlinking a provider that is not linked is refused
    Given user with email "unlink-missing@test.com" and password "passWORD1" exists
    And I am authenticated as user "unlink-missing@test.com"
    When I unlink the "github" social identity through GraphQL
    Then graphql error message should be "This provider is not linked to your account"
    And the graphql error code should be "SOCIAL_IDENTITY_NOT_FOUND"
    And the graphql error status should be "404"

  Scenario: A user cannot unlink another user's provider
    Given user with email "unlink-victim@test.com" and password "passWORD1" exists
    And the "github" account "unlink-victim" is linked to user "unlink-victim@test.com"
    And user with email "unlink-attacker@test.com" and password "passWORD1" exists
    And I am authenticated as user "unlink-attacker@test.com"
    When I unlink the "github" social identity through GraphQL
    Then graphql error message should be "This provider is not linked to your account"
    And user "unlink-victim@test.com" should have a linked "github" identity

  Scenario: Unlinking requires a token
    When I unlink the "github" social identity through GraphQL
    Then the GraphQL response should contain an authorization error

  Scenario: Unlinking requires a recent sign-in
    Given user with email "unlink-stale@test.com" and password "passWORD1" exists
    And the "github" account "unlink-stale" is linked to user "unlink-stale@test.com"
    And I am authenticated as user "unlink-stale@test.com"
    And user "unlink-stale@test.com" has not completed high-trust re-auth recently
    When I unlink the "github" social identity through GraphQL
    Then graphql error message should be "Re-authentication required."
    And the graphql error code should be "REAUTHENTICATION_REQUIRED"
    And user "unlink-stale@test.com" should have a linked "github" identity

  Scenario: With two-factor authentication on, unlinking needs the second factor
    Given user with email "unlink-2fa@test.com" and password "passWORD1" exists
    And user "unlink-2fa@test.com" has 2FA enabled with recovery codes
    And the "github" account "unlink-2fa" is linked to user "unlink-2fa@test.com"
    And I am authenticated as user "unlink-2fa@test.com"
    When I unlink the "github" social identity through GraphQL
    Then graphql error message should be "Two-factor code required."
    And the graphql error code should be "FORBIDDEN"
    And user "unlink-2fa@test.com" should have a linked "github" identity

  Scenario: Social unlink rate limit is enforced per user
    Given user with email "unlink-rate@test.com" and password "passWORD1" exists
    And the "github" account "unlink-rate" is linked to user "unlink-rate@test.com"
    And I am authenticated as user "unlink-rate@test.com"
    And 5 social unlink requests have been sent within 1 minute
    When I unlink the "github" social identity through GraphQL
    Then the response status code should be 429
    And user "unlink-rate@test.com" should have a linked "github" identity
