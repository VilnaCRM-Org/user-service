Feature: Health probes of the service
  In order to keep a failing dependency from restarting the service
  As an operator
  I want liveness to answer without the dependencies and readiness to name the key material

  Scenario: Liveness keeps answering while a dependency is down
    Given the database is not available
    When I send a "GET" request to "/healthz"
    Then the response status code should be 200

  Scenario: Readiness fails when the key material is not readable
    Given the key material is not readable
    When I send a "GET" request to "/api/health"
    Then the response status code should be 500
    And the response body should contain "Key material is not readable"
