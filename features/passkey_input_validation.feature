Feature: Passkey input validation
  As an API consumer
  I want unknown fields on passkey endpoints to be rejected
  So that malformed requests get a documented 400 instead of a server error

  Scenario: Passkey sign-up options with an unknown field is rejected
    Given submitting passkey sign-up options for "unknown-field@test.com" with unknown field ".exe"
    When POST request is send to "/api/passkeys/signup/options"
    Then the response status code should be 400
