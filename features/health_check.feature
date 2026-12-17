Feature: Health Check Operations
  In order to ensure system components are functioning
  As an administrator
  I want to be able to verify the health of various subsystems

  Scenario: Checking the health of the entire system
    When I send a "GET" request to "/api/health"
    Then the response status code should be 204

  Scenario: Liveness keeps answering while a dependency is down
    Given the database is not available
    When I send a "GET" request to "/healthz"
    Then the response status code should be 200

  Scenario: Readiness fails when the database is not available
    Given the database is not available
    When I send a "GET" request to "/api/health"
    Then the response status code should be 500
    And the response body should contain "Database is not available"

  Scenario: Readiness fails when the cache is not working
    Given the cache is not working
    When I send a "GET" request to "/api/health"
    Then the response status code should be 500
    And the response body should contain "Cache is not working"

  Scenario: Readiness fails when the message broker is not available
    Given the message broker is not available
    When I send a "GET" request to "/api/health"
    Then the response status code should be 500
    And the response body should contain "Message broker is not available"

  Scenario: Readiness fails when the key material is not readable
    Given the key material is not readable
    When I send a "GET" request to "/api/health"
    Then the response status code should be 500
    And the response body should contain "Key material is not readable"
