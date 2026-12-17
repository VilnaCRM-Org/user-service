Feature: HTTP surface
  In order to rely on uniform behaviour
  As an API client
  I want liveness, error documents and response headers to follow one contract

  Scenario: Liveness
    When GET request is send to "/ping"
    Then the response status code should be 200
    And the response should contain "pong"

  Scenario: Unknown route
    Given I am authenticated as user "unknown-route@test.com"
    When GET request is send to "/api/unknown"
    Then the response status code should be 404
    And the "content-type" header should contain "application/problem+json"

  Scenario: Unsupported method
    When DELETE request is send to "/api/docs"
    Then the response status code should be 405
    And the response should have header "allow" containing "GET"
    And the "content-type" header should contain "application/problem+json"

  Scenario: Unsupported media type
    When POST request is send to "/api/graphql" with content type "text/plain" and body:
      """
      query=plain
      """
    Then the response status code should be 415
    And the response should be RFC 7807 problem+json

  Scenario: Malformed JSON
    When POST request is send to "/api/graphql" with body:
      """
      {not json
      """
    Then the response status code should be 400
    And the response should be RFC 7807 problem+json

  Scenario: A body that is not a GraphQL request
    When POST request is send to "/api/graphql" with body:
      """
      {"operation": "x"}
      """
    Then the response status code should be 422
    And the response should be RFC 7807 problem+json

  Scenario: Request id and security headers
    When GET request is send to "/ping"
    Then the response should have header "x-request-id"
    And the response should have header "x-content-type-options" with value "nosniff"
    And the response should have header "x-frame-options" with value "DENY"
    And the response should have header "referrer-policy" with value "strict-origin-when-cross-origin"
    And the response should have header "content-security-policy" containing "frame-ancestors 'none'"
    And the response should not have header "server"
