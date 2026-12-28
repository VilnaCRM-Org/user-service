Feature: Metrics and trace context
  In order to operate the service
  As an operator
  I want every request to be counted under its route and logged with its trace

  Scenario: A request continues the trace of the caller and is counted under its route
    Given the request carries the trace "0af7651916cd43dd8448eb211c80319c"
    When GET request is sent to "/api/example_api_resources"
    Then the response status code should be 200
    And the access log line should carry the trace id "0af7651916cd43dd8448eb211c80319c"
    And the metrics should count 1 "GET" request to the route "/api/example_api_resources" with status 200

  Scenario: A request without a trace gets one
    When GET request is sent to "/api/nowhere"
    Then the response status code should be 404
    And the access log line should carry a generated trace id
    And the metrics should count 1 "GET" request to the route "unmatched" with status 404
