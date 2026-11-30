Feature: User GraphQL Operations
  In order to manage users
  As a system administrator
  I want to perform GraphQL operations on user records

  Scenario: Creating user
    Given I am authenticated as user "gql-ops-auth@test.com"
    And requesting to return user's id and email
    And creating user with email "graphqltest@mail.com" initials "name surname" password "passWORD1"
    When graphQL request is send
    Then mutation response should return requested fields

  Scenario: Creating a user with duplicate email
    Given I am authenticated as user "gql-ops-auth2@test.com"
    And requesting to return user's id and email
    And user with email "graphqltest@mail.com2" exists
    And creating user with email "graphqltest@mail.com2" initials "name surname" password "passWORD1"
    When graphQL request is send
    Then graphql error message should be "email: This email address is already registered"

  Scenario: Creating a user with invalid email
    Given I am authenticated as user "gql-ops-auth3@test.com"
    And requesting to return user's id and email
    And creating user with email "graphqlTest" initials "name surname" password "passWORD1"
    When graphQL request is send
    Then graphql error message should be "email: This value is not a valid email address."

  Scenario: Creating a user with password with no uppercase letters
    Given I am authenticated as user "gql-ops-auth4@test.com"
    And requesting to return user's id and email
    And creating user with email "graphql-password-uppercase@example.com" initials "name surname" password "password1"
    When graphQL request is send
    Then graphql error message should be "password: Password must contain at least one uppercase letter"

  Scenario: Creating a user with password with no numbers
    Given I am authenticated as user "gql-ops-auth5@test.com"
    And requesting to return user's id and email
    And creating user with email "graphql-password-number@example.com" initials "name surname" password "passWORD"
    When graphQL request is send
    Then graphql error message should be "password: Password must contain at least one number"

  Scenario: Creating a user with too short password
    Given I am authenticated as user "gql-ops-auth6@test.com"
    And requesting to return user's id and email
    And creating user with email "graphql-password-short@example.com" initials "name surname" password "WORD1"
    When graphQL request is send
    Then graphql error message should be "password: Password must be between 8 and 64 characters long"

  Scenario: Creating a user with initials that contains only spaces
    Given I am authenticated as user "gql-ops-auth7@test.com"
    And requesting to return user's id and email
    And creating user with email "graphql-initials-spaces@example.com" initials " " password "passWORD1"
    When graphQL request is send
    Then graphql error message should be "initials: Initials cannot consist only of spaces"

  Scenario: Updating user email only makes the new address pending
    Given I am authenticated as user "gql-ops-auth8@test.com" with id "8be90127-9840-4235-a6da-39b8debfb110"
    And requesting to return user's id
    And requesting to additionally return user's email field
    And requesting to additionally return user's pendingEmail field
    And user with id "8be90127-9840-4235-a6da-39b8debfb110" and password "passWORD1" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb110" and password "passWORD1" to new email "testUpdateGraphQL@mail.com"
    When graphQL request is send
    Then mutation response user "email" should be "gql-ops-auth8@test.com"
    And mutation response user "pendingEmail" should be "testUpdateGraphQL@mail.com"

  Scenario: Updating user to duplicate email
    Given I am authenticated as user "gql-ops-auth9@test.com" with id "8be90127-9840-4235-a6da-39b8debfb111"
    And requesting to return user's id and email
    And user with email "testUpdateGraphQL2@mail.com" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb111" and password "passWORD1" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb111" and password "passWORD1" to new email "testUpdateGraphQL2@mail.com"
    When graphQL request is send
    Then graphql error message should be "email: This email address is already registered"

  Scenario: Updating user keeping own unchanged email
    Given I am authenticated as user "gql-own-email1@test.com" with id "8be90127-9840-4235-a6da-39b8debfb114"
    And requesting to return user's id, email and initials
    And user with id "8be90127-9840-4235-a6da-39b8debfb114" and password "passWORD1" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb114" and password "passWORD1" to email "gql-own-email1@test.com" and initials "New Name"
    When graphQL request is send
    Then mutation response should return requested fields

  Scenario: Updating user resubmitting own email with different letter case keeps the stored email
    Given I am authenticated as user "gql-own-email2@test.com" with id "8be90127-9840-4235-a6da-39b8debfb115"
    And requesting to return user's id
    And requesting to additionally return user's initials field
    And requesting to additionally return user's email field
    And requesting to additionally return user's confirmed field
    And user with id "8be90127-9840-4235-a6da-39b8debfb115" and password "passWORD1" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb115" is confirmed
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb115" and password "passWORD1" to email "Gql-Own-Email2@test.com" and initials "Other Name"
    When graphQL request is send
    Then mutation response user "initials" should be "Other Name"
    And mutation response user "email" should be "gql-own-email2@test.com"
    And mutation response user "confirmed" should be "true"

  Scenario: Updating user with wrong password
    Given I am authenticated as user "gql-ops-auth10@test.com" with id "8be90127-9840-4235-a6da-39b8debfb111"
    And requesting to return user's id and email
    And user with id "8be90127-9840-4235-a6da-39b8debfb111" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb111" and password "wrongpassWORD1" to new email "testUpdateGraphQLWrong@mail.com"
    When graphQL request is send
    Then graphql error message should be "Old password is invalid"

  Scenario: Updating initials of a user whose stored password breaks the password rules
    Given I am authenticated as user "gql-legacy-pwd1@test.com" with id "8be90127-9840-4235-a6da-39b8debfb120"
    And requesting to return user's id and initials
    And user with id "8be90127-9840-4235-a6da-39b8debfb120" and password "password1" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb120" and password "password1" to new initials "New Name"
    When graphQL request is send
    Then mutation response should return requested fields

  Scenario: Setting a compliant new password for a user whose stored password breaks the password rules
    Given I am authenticated as user "gql-legacy-pwd2@test.com" with id "8be90127-9840-4235-a6da-39b8debfb121"
    And requesting to return user's id
    And user with id "8be90127-9840-4235-a6da-39b8debfb121" and password "password1" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb121" and password "password1" to new password "passWORD2"
    When graphQL request is send
    Then mutation response should return requested fields

  Scenario: Updating user with a non-compliant new password
    Given I am authenticated as user "gql-legacy-pwd3@test.com" with id "8be90127-9840-4235-a6da-39b8debfb122"
    And requesting to return user's id
    And user with id "8be90127-9840-4235-a6da-39b8debfb122" and password "password1" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb122" and password "password1" to new password "password2"
    When graphQL request is send
    Then graphql error message should be "newPassword: Password must contain at least one uppercase letter"

  Scenario: Updating user with a wrong current password that breaks the password rules
    Given I am authenticated as user "gql-legacy-pwd4@test.com" with id "8be90127-9840-4235-a6da-39b8debfb123"
    And requesting to return user's id
    And user with id "8be90127-9840-4235-a6da-39b8debfb123" and password "password1" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb123" and password "short" to new initials "New Name"
    When graphQL request is send
    Then graphql error message should be "Old password is invalid"

  Scenario: Updating user with a blank current password
    Given I am authenticated as user "gql-legacy-pwd5@test.com" with id "8be90127-9840-4235-a6da-39b8debfb124"
    And requesting to return user's id and email
    And user with id "8be90127-9840-4235-a6da-39b8debfb124" and password "password1" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb124" and password "" to new email "gql-blank-pwd@mail.com"
    When graphQL request is send
    Then graphql error message should be "password: This value should not be blank."

  Scenario: Updating a non-existing user
    Given I am authenticated as user "gql-ops-auth11@test.com"
    And requesting to return user's id and email
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb112" and password "passWORD1" to new email "testUpdateGraphQL@mail.com"
    When graphQL request is send
    Then graphql error message should be 'Item "/api/users/8be90127-9840-4235-a6da-39b8debfb112" not found.'

  Scenario: Updating user to invalid email
    Given I am authenticated as user "gql-ops-auth12@test.com" with id "8be90127-9840-4235-a6da-39b8debfb111"
    And requesting to return user's id and email
    And user with id "8be90127-9840-4235-a6da-39b8debfb111" exists
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb111" and password "passWORD1" to new email "test"
    When graphQL request is send
    Then graphql error message should be "email: This value is not a valid email address."

  Scenario: Deleting user
    Given I am authenticated as user "gql-ops-auth13@test.com" with id "8be90127-9840-4235-a6da-39b8debfb111"
    And requesting to return user's id
    And user with id "8be90127-9840-4235-a6da-39b8debfb111" exists
    And deleting user with id "8be90127-9840-4235-a6da-39b8debfb111"
    When graphQL request is send
    Then mutation response should return requested fields

  Scenario: Deleting non-existing user
    Given I am authenticated as user "gql-ops-auth14@test.com"
    And requesting to return user's id
    And deleting user with id "8be90127-9840-4235-a6da-39b8debfb112"
    When graphQL request is send
    Then graphql error message should be 'Item "/api/users/8be90127-9840-4235-a6da-39b8debfb112" not found.'

  Scenario: Confirm user
    Given I am authenticated as user "gql-ops-auth15@test.com"
    And requesting to return user's id and email
    And user with id "8be90127-9840-4235-a6da-39b8debfb113" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb113" has confirmation token "confirmationToken"
    And confirming user with token "confirmationToken" via graphQl
    When graphQL request is send
    Then mutation response should return requested fields

  Scenario: Confirm with expired token
    Given I am authenticated as user "gql-ops-auth16@test.com"
    And requesting to return user's id and email
    And confirming user with token "expiredToken" via graphQl
    When graphQL request is send
    Then graphql error message should be "Token not found"

  Scenario: Resend email to user
    Given I am authenticated as user "gql-ops-auth17@test.com" with id "8be90127-9840-4235-a6da-39b8debfb113"
    And requesting to return user's id and email
    And user with id "8be90127-9840-4235-a6da-39b8debfb113" exists
    And resending email to user with id "8be90127-9840-4235-a6da-39b8debfb113"
    When graphQL request is send
    Then mutation response should return requested fields

  Scenario: Resend email non-existing to user
    Given I am authenticated as user "gql-ops-auth18@test.com"
    And requesting to return user's id and email
    And resending email to user with id "8be90127-9840-4235-a6da-39b8debfb112"
    When graphQL request is send
    Then graphql error message should be 'Item "/api/users/8be90127-9840-4235-a6da-39b8debfb112" not found.'

  Scenario: Getting user
    Given I am authenticated as user "gql-ops-auth19@test.com" with id "8be90127-9840-4235-a6da-39b8debfb113"
    And requesting to return user's id and email
    And user with id "8be90127-9840-4235-a6da-39b8debfb113" exists
    And getting user with id "8be90127-9840-4235-a6da-39b8debfb113"
    When graphQL request is send
    Then query response should return requested fields

  Scenario: Getting non-existing user
    Given I am authenticated as user "gql-ops-auth20@test.com"
    And requesting to return user's id and email
    And getting user with id "8be90127-9840-4235-a6da-39b8debfb112"
    When graphQL request is send
    Then graphql response should be null

  Scenario: Getting a user with invalid uuid
    Given I am authenticated as user "gql-ops-auth21@test.com"
    And requesting to return user's id and email
    And getting user with id "8be90127-9840-4235-a6da-39b8debfb221a"
    When graphQL request is send
    Then graphql response should be null

  Scenario: Getting a user with invalid id
    Given I am authenticated as user "gql-ops-auth22@test.com"
    And requesting to return user's id and email
    And getting user with id "aaaaaa"
    When graphQL request is send
    Then graphql response should be null

  Scenario: Getting the current user with a Bearer token
    Given I am authenticated as user "gql-ops-me1@test.com" with id "8be90127-9840-4235-a6da-39b8debfb114"
    And requesting to return user's id, email, initials and confirmed status
    And getting the current user
    When graphQL request is send
    Then query response should return requested fields
    And query response should be the user with id "8be90127-9840-4235-a6da-39b8debfb114"
    And query response should contain the user's initials and confirmed status

  Scenario: Getting the current user returns the same id as the user query
    Given I am authenticated as user "gql-ops-me2@test.com" with id "8be90127-9840-4235-a6da-39b8debfb115"
    And requesting to return user's id and email
    And getting user with id "8be90127-9840-4235-a6da-39b8debfb115"
    When graphQL request is send
    Then query response should be the user with id "8be90127-9840-4235-a6da-39b8debfb115"
    Given getting the current user
    When graphQL request is send
    Then query response should be the user with id "8be90127-9840-4235-a6da-39b8debfb115"

  Scenario: Getting the current user with the session cookie
    Given I am authenticated via session cookie as user "gql-ops-me3@test.com" with id "8be90127-9840-4235-a6da-39b8debfb117"
    And requesting to return user's id and email
    And getting the current user
    When graphQL request is send
    Then query response should be the user with id "8be90127-9840-4235-a6da-39b8debfb117"

  Scenario: Getting the current user is rejected when the token's user no longer exists
    Given I am authenticated as user "gql-ops-me4@test.com" with id "8be90127-9840-4235-a6da-39b8debfb116"
    And user with id "8be90127-9840-4235-a6da-39b8debfb116" no longer exists
    And requesting to return user's id and email
    And getting the current user
    When graphQL request is send
    Then the response status code should be 401
    And the error message should be "Authentication required."

  Scenario: Getting collection of users
    Given I am authenticated as user "gql-ops-auth23@test.com"
    And requesting to return user's id and email
    And getting collection of users
    When graphQL request is send
    Then collection of users should be returned
