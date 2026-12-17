Feature: Access token gate
  In order to keep unauthenticated callers out of the API
  As the system
  I want every protected path to demand a valid RS256 access token and public paths to ignore it

  Scenario: A protected path without a token is a 401 problem with a challenge
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401
    And the response should be RFC 7807 problem+json
    And the response should have header "WWW-Authenticate" with value "Bearer"

  Scenario: A token with a wrong issuer is rejected
    Given I have a JWT with issuer "wrong-issuer"
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401
    And the response should have header "WWW-Authenticate" with value "Bearer"

  Scenario: A token with a wrong audience is rejected
    Given I have a JWT with audience "wrong-audience"
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: A token signed with HS256 is rejected
    Given I have a JWT signed with algorithm "HS256"
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: A token signed with the none algorithm is rejected
    Given I have a JWT signed with algorithm "none"
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: An expired token is rejected
    Given I have an expired JWT
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: A token that is not valid yet is rejected
    Given I have a JWT with nbf set to 1 hour in the future
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: A token that expires exactly now is rejected
    Given I have a JWT with exp set to the current time
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: A token without a subject is rejected
    Given I have a JWT without the "sub" claim
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: A token with roles but no session is rejected
    Given I have a JWT without the "sid" claim
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: A token with a tampered payload is rejected
    Given I have a JWT with tampered payload
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: A malformed token is rejected
    Given I have a malformed JWT "not.a.valid.jwt"
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: An empty Authorization header is rejected
    Given I have an empty Authorization header
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: A bearer token with an extra leading space is rejected
    Given I have a Bearer token with extra leading space
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 401

  Scenario: A valid token passes the gate
    Given I am authenticated as user "gate@test.com"
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should not be 401

  Scenario: A token with extra claims passes the gate
    Given I have a JWT with valid claims and an extra claim "custom_field" = "value"
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should not be 401

  Scenario: A token that is valid from exactly now passes the gate
    Given I have a JWT with nbf set to the current time
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should not be 401

  Scenario: A user token is not enough for the batch endpoint
    Given I am authenticated as user "batch-user@test.com" with role "ROLE_USER"
    When POST request is send to "/api/users/batch"
    Then the response status code should be 403
    And the response should be RFC 7807 problem+json

  Scenario: A service token passes the gate of the batch endpoint
    Given I am authenticated with role "ROLE_SERVICE"
    When POST request is send to "/api/users/batch"
    Then the response status code should not be 401
    And the response status code should not be 403

  Scenario: A public path ignores a wrong token
    Given I have a malformed JWT "not.a.valid.jwt"
    When GET request is send to "/api/health"
    Then the response status code should be 204
