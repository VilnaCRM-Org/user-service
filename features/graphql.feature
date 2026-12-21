Feature: GraphQL endpoint
  In order to use the API over GraphQL
  As an API client
  I want one endpoint that executes operations and reports errors in the response

  Scenario: An operation is executed
    When the GraphQL operation is sent:
      """
      { __typename }
      """
    Then the response status code should be 200
    And the GraphQL response should have no errors
    And the response should contain "Query"

  Scenario: An unknown field is an error of the operation
    When the GraphQL operation is sent:
      """
      { doesNotExist }
      """
    Then the response status code should be 200
    And the response should contain "errors"

  Scenario: The explorer is served in development
    When GET request is send to "/api/graphql"
    Then the response status code should be 200
    And the "content-type" header should contain "text/html"
    And the response should contain "GraphiQL"
