Feature: User Operations
  In order to manage users
  As a system administrator
  I want to perform CRUD operations on user records

  Scenario: Retrieving the list of users
    Given I am authenticated as user "list-auth@test.com"
    When GET request is send to "/api/users?page=1&itemsPerPage=10"
    Then the response status code should be 200
    And the response should contain a list of users

  Scenario: Retrieving the list of users with missing pagination value
    Given I am authenticated as user "list-auth2@test.com"
    When GET request is send to "/api/users?page=1&itemsPerPage="
    Then the response status code should be 400
    And the error message should be "Page and itemsPerPage must be greater than or equal to 1."

  Scenario: Retrieving the list of users with wrong params
    Given I am authenticated as user "list-auth3@test.com"
    When GET request is send to "/api/users?page=1&itemsPerPage=-100"
    Then the response status code should be 400

  Scenario: Creating a user
    Given creating user with email "test-ops@mail.com", initials "name surname", password "passWORD1"
    When POST request is send to "/api/users"
    Then the response status code should be 201
    And user with email "test-ops@mail.com" and initials "name surname" should be returned

  Scenario: Creating a user with duplicate email
    Given user with email "test2-ops@mail.com" exists
    And creating user with email "test2-ops@mail.com", initials "name surname", password "passWORD1"
    When POST request is send to "/api/users"
    Then the response status code should be 422
    And violation should be "This email address is already registered"

  Scenario: Creating a user with invalid email
    Given creating user with email "test", initials "name surname", password "passWORD1"
    When POST request is send to "/api/users"
    Then the response status code should be 422
    And violation should be "This value is not a valid email address."

  Scenario: Creating a user with password with no uppercase letters
    Given creating user with email "testPass1@mail.com", initials "name surname", password "password1"
    When POST request is send to "/api/users"
    Then the response status code should be 422
    And violation should be "Password must contain at least one uppercase letter"

  Scenario: Creating a user with password with no numbers
    Given creating user with email "testPass2@mail.com", initials "name surname", password "passWORD"
    When POST request is send to "/api/users"
    Then the response status code should be 422
    And violation should be "Password must contain at least one number"

  Scenario: Creating a user with too short password
    Given creating user with email "testPass3@mail.com", initials "name surname", password "pass"
    When POST request is send to "/api/users"
    Then the response status code should be 422
    And violation should be "Password must be between 8 and 64 characters long"

  Scenario: Creating a user with initials that contains only spaces
    Given creating user with email "testPass3@mail.com", initials " ", password "passWORD1"
    When POST request is send to "/api/users"
    Then the response status code should be 422
    And violation should be "Initials cannot consist only of spaces"

  Scenario: Creating a user with no input
    Given sending empty body
    When POST request is send to "/api/users"
    Then the response status code should be 422
    And violation should be "This value should not be blank."
    And violation should be "This value should not be blank."
    And violation should be "This value should not be blank."

  Scenario: Creating a batch of users
    Given I am authenticated with role "ROLE_SERVICE"
    And sending a batch of users
    And with user with email "batch1-ops@mail.com", initials "name surname", password "passWORD1"
    And with user with email "batch2-ops@mail.com", initials "name surname", password "passWORD1"
    When POST request is send to "/api/users/batch"
    Then the response status code should be 201
    And the response should contain a list of users

  Scenario: Creating a batch of users with duplicate email
    Given I am authenticated with role "ROLE_SERVICE"
    And user with email "batch-existing-ops@mail.com" exists
    And sending a batch of users
    And with user with email "batch-existing-ops@mail.com", initials "name surname", password "passWORD1"
    When POST request is send to "/api/users/batch"
    Then the response status code should be 422
    And violation should be "This email address is already registered"

  Scenario: Creating a batch of users invalid email
    Given I am authenticated with role "ROLE_SERVICE"
    And sending a batch of users
    And with user with email "test", initials "name surname", password "passWORD1"
    When POST request is send to "/api/users/batch"
    Then the response status code should be 422
    And violation should be "This value is not a valid email address."

  Scenario: Creating a batch of users with password with no uppercase letters
    Given I am authenticated with role "ROLE_SERVICE"
    And sending a batch of users
    And with user with email "batch-upper-ops@mail.com", initials "name surname", password "password1"
    When POST request is send to "/api/users/batch"
    Then the response status code should be 422
    And violation should be "Password must contain at least one uppercase letter"

  Scenario: Creating a batch of users with password with no numbers
    Given I am authenticated with role "ROLE_SERVICE"
    And sending a batch of users
    And with user with email "batch-number-ops@mail.com", initials "name surname", password "passWORD"
    When POST request is send to "/api/users/batch"
    Then the response status code should be 422
    And violation should be "Password must contain at least one number"

  Scenario: Creating a batch of users with too short password
    Given I am authenticated with role "ROLE_SERVICE"
    And sending a batch of users
    And with user with email "batch-short-ops@mail.com", initials "name surname", password "pAss1"
    When POST request is send to "/api/users/batch"
    Then the response status code should be 422
    And violation should be "Password must be between 8 and 64 characters long"

  Scenario: Creating a batch of users with initials that contains only spaces
    Given I am authenticated with role "ROLE_SERVICE"
    And sending a batch of users
    And with user with email "batch-spaces-ops@mail.com", initials " ", password "pAss1"
    When POST request is send to "/api/users/batch"
    Then the response status code should be 422
    And violation should be "Initials cannot consist only of spaces"

  Scenario: Creating a batch of users with an empty batch
    Given I am authenticated with role "ROLE_SERVICE"
    And sending a batch of users
    When POST request is send to "/api/users/batch"
    Then the response status code should be 422
    And violation should be "Batch should have at least one user"

  Scenario: Creating a batch of users above the maximum batch size
    Given I am authenticated with role "ROLE_SERVICE"
    And sending a batch of users
    And with 101 generated users in the batch
    When POST request is send to "/api/users/batch"
    Then the response status code should be 422
    And violation should be "Batch must not contain more than 100 users"

  Scenario: Creating a batch of users with a duplicate emails in a batch
    Given I am authenticated with role "ROLE_SERVICE"
    And sending a batch of users
    And with user with email "batch-dup-ops@mail.com", initials "name surname", password "passWORD1"
    And with user with email "batch-dup-ops@mail.com", initials "name surname", password "passWORD1"
    When POST request is send to "/api/users/batch"
    Then the response status code should be 422
    And violation should be "Duplicate email in a batch"

  Scenario: Getting a user
    Given I am authenticated as user "get-auth@test.com" with id "8be90127-9840-4235-a6da-39b8debfb220"
    And user with id "8be90127-9840-4235-a6da-39b8debfb220" exists
    When GET request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb220"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb220" should be returned

  Scenario: Getting a non-existing user
    Given I am authenticated as user "get-auth2@test.com"
    When GET request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb221"
    Then the response status code should be 404
    And the error message should be "Not Found"

  Scenario: Getting a user with invalid uuid
    Given I am authenticated as user "get-auth3@test.com"
    When GET request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb221a"
    Then the response status code should be 404
    And the error message should be "Not Found"

  Scenario: Getting a user with invalid id
    Given I am authenticated as user "get-auth4@test.com"
    When GET request is send to "/api/users/aaaaaa"
    Then the response status code should be 404
    And the error message should be "Not Found"

  Scenario: Deleting a user
    Given I am authenticated as user "del-auth@test.com" with id "8be90127-9840-4235-a6da-39b8debfb220"
    And user with id "8be90127-9840-4235-a6da-39b8debfb220" exists
    And user "del-auth@test.com" has completed high-trust re-auth within 5 minutes
    When DELETE request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb220"
    Then the response status code should be 204

  Scenario: Deleting a user needs a recent sign-in
    Given I am authenticated as user "del-stale@test.com" with id "8be90127-9840-4235-a6da-39b8debfb230"
    And user with id "8be90127-9840-4235-a6da-39b8debfb230" exists
    And user "del-stale@test.com" has not completed high-trust re-auth recently
    When DELETE request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb230"
    Then the response status code should be 403
    And the error message should be "Re-authentication required."
    And user with id "8be90127-9840-4235-a6da-39b8debfb230" should have email "del-stale@test.com"

  Scenario: Deleting a user with two-factor authentication needs the code in the body
    Given I am authenticated as user "del-2fa@test.com" with id "8be90127-9840-4235-a6da-39b8debfb231"
    And user with id "8be90127-9840-4235-a6da-39b8debfb231" exists
    And user "del-2fa@test.com" has 2FA enabled with recovery codes
    When DELETE request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb231"
    Then the response status code should be 403
    And the error message should be "Two-factor code required."
    When DELETE request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb231" with body:
      """
      {"twoFactorCode": "WRNG-CODE"}
      """
    Then the response status code should be 401
    And the error message should be "Invalid two-factor code."
    And user with id "8be90127-9840-4235-a6da-39b8debfb231" should have email "del-2fa@test.com"
    When DELETE request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb231" with body:
      """
      {"twoFactorCode": "ABCD-EFGH"}
      """
    Then the response status code should be 204

  Scenario: Deleting a non-existing user
    Given I am authenticated as user "del-auth2@test.com"
    When DELETE request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb221"
    Then the response status code should be 404
    And the error message should be "Not Found"

  Scenario: Replacing user
    Given I am authenticated as user "put-auth@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" and password "passWORD1" exists
    And updating user with email "testput@mail.com", initials "name surname", oldPassword "passWORD1", newPassword "passWORD2"
    When PUT request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" should be returned

  Scenario: Replacing user resubmitting own email with different letter case
    Given I am authenticated as user "put-case@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" and password "passWORD1" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" is confirmed
    And updating user with email "Put-Case@test.com", initials "case name", oldPassword "passWORD1", newPassword "passWORD1"
    When PUT request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 200
    And user with email "put-case@test.com" and initials "case name" should be returned
    And the user should have "confirmed" set to "true"

  Scenario: Replacing user with wrong password
    Given I am authenticated as user "put-auth2@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" and password "passWORD1" exists
    And updating user with email "testput@mail.com", initials "name surname", oldPassword "wrongpassWORD1", newPassword "passWORD12"
    When PUT request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 400
    And the error message should be "Old password is invalid"

  Scenario: Replacing a user whose stored password breaks the password rules
    Given I am authenticated as user "put-legacy1@test.com" with id "8be90127-9840-4235-a6da-39b8debfb234"
    And user with id "8be90127-9840-4235-a6da-39b8debfb234" and password "password1" exists
    And updating user with email "put-legacy1-new@mail.com", initials "name surname", oldPassword "password1", newPassword "passWORD2"
    When PUT request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb234"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb234" should be returned

  Scenario: Replacing a user with a non-compliant new password
    Given I am authenticated as user "put-legacy2@test.com" with id "8be90127-9840-4235-a6da-39b8debfb235"
    And user with id "8be90127-9840-4235-a6da-39b8debfb235" and password "password1" exists
    And updating user with email "put-legacy2-new@mail.com", initials "name surname", oldPassword "password1", newPassword "password2"
    When PUT request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb235"
    Then the response status code should be 422
    And violation should be "Password must contain at least one uppercase letter"

  Scenario: Replacing a user with a wrong current password that breaks the password rules
    Given I am authenticated as user "put-legacy3@test.com" with id "8be90127-9840-4235-a6da-39b8debfb236"
    And user with id "8be90127-9840-4235-a6da-39b8debfb236" and password "password1" exists
    And updating user with email "put-legacy3-new@mail.com", initials "name surname", oldPassword "short", newPassword "passWORD2"
    When PUT request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb236"
    Then the response status code should be 400
    And the error message should be "Old password is invalid"

  Scenario: Replacing a non-existing user
    Given I am authenticated as user "put-auth3@test.com"
    When PUT request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb221"
    Then the response status code should be 404
    And the error message should be "Not Found"

  Scenario: Replacing user with duplicate email
    Given I am authenticated as user "put-auth4@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" and password "passWORD1" exists
    And user with email "test3@mail.com" exists
    And updating user with email "test3@mail.com", initials "name surname", oldPassword "passWORD1", newPassword "passWORD1"
    When PUT request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 422
    And violation should be "This email address is already registered"

  Scenario: Replacing user with invalid email
    Given I am authenticated as user "put-auth5@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" exists
    And updating user with email "test", initials "name surname", oldPassword "passWORD1", newPassword "passWORD1"
    When PUT request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 422
    And violation should be "This value is not a valid email address."

  Scenario: Replacing a user with no input
    Given I am authenticated as user "put-auth6@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" exists
    And sending empty body
    When PUT request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 422
    And violation should be "This value should not be blank."
    And violation should be "This value should not be blank."
    And violation should be "This value should not be blank."
    And violation should be "This value should not be blank."

  Scenario: Updating user
    Given I am authenticated as user "patch-auth@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" and password "passWORD1" exists
    And updating user with email "testupdate@mail.com", initials "name surname", oldPassword "passWORD1", newPassword "passWORD1"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" should be returned

  Scenario: Updating user without optional fields
    Given I am authenticated as user "patch-auth2@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" and password "passWORD1" exists
    And updating user with oldPassword "passWORD1"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" should be returned

  Scenario: Updating user with wrong password
    Given I am authenticated as user "patch-auth3@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" and password "passWORD1" exists
    And updating user with email "testpatch@mail.com", initials "name surname", oldPassword "wrongpassWORD1", newPassword "passWORD1"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 400
    And the error message should be "Old password is invalid"

  Scenario: Updating initials of a user whose stored password breaks the password rules
    Given I am authenticated as user "patch-legacy1@test.com" with id "8be90127-9840-4235-a6da-39b8debfb230"
    And user with id "8be90127-9840-4235-a6da-39b8debfb230" and password "password1" exists
    And updating user with email "patch-legacy1-new@mail.com", initials "New Name", oldPassword "password1"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb230"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb230" should be returned

  Scenario: Setting a compliant new password for a user whose stored password breaks the password rules
    Given I am authenticated as user "patch-legacy2@test.com" with id "8be90127-9840-4235-a6da-39b8debfb231"
    And user with id "8be90127-9840-4235-a6da-39b8debfb231" and password "password1" exists
    And updating user with email "patch-legacy2-new@mail.com", initials "name surname", oldPassword "password1", newPassword "passWORD2"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb231"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb231" should be returned

  Scenario: Updating user with a non-compliant new password
    Given I am authenticated as user "patch-legacy3@test.com" with id "8be90127-9840-4235-a6da-39b8debfb232"
    And user with id "8be90127-9840-4235-a6da-39b8debfb232" and password "password1" exists
    And updating user with email "patch-legacy3-new@mail.com", initials "name surname", oldPassword "password1", newPassword "password2"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb232"
    Then the response status code should be 422
    And violation should be "Password must contain at least one uppercase letter"

  Scenario: Updating user with a wrong current password that breaks the password rules
    Given I am authenticated as user "patch-legacy4@test.com" with id "8be90127-9840-4235-a6da-39b8debfb233"
    And user with id "8be90127-9840-4235-a6da-39b8debfb233" and password "password1" exists
    And updating user with email "patch-legacy4-new@mail.com", initials "name surname", oldPassword "short"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb233"
    Then the response status code should be 400
    And the error message should be "Old password is invalid"

  Scenario: Updating a non-existing user
    Given I am authenticated as user "patch-auth4@test.com"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb221"
    Then the response status code should be 404
    And the error message should be "Not Found"

  Scenario: Updating user with duplicate email
    Given I am authenticated as user "patch-auth5@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" and password "passWORD1" exists
    And user with email "test4@mail.com" exists
    And updating user with email "test4@mail.com", initials "name surname", oldPassword "passWORD1", newPassword "passWORD1"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 422
    And violation should be "This email address is already registered"

  Scenario: Updating user with invalid email
    Given I am authenticated as user "patch-auth6@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" exists
    And updating user with email "test", initials "name surname", oldPassword "passWORD1", newPassword "passWORD1"
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 422
    And violation should be "This value is not a valid email address."

  Scenario: Updating user with a blank current password
    Given I am authenticated as user "patch-auth7@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" exists
    And updating user with a blank oldPassword
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222"
    Then the response status code should be 422
    And violation should be "This value should not be blank."

  Scenario: Updating user with no input is a no-op
    Given I am authenticated as user "patch-noop@test.com" with id "8be90127-9840-4235-a6da-39b8debfb226"
    And user with id "8be90127-9840-4235-a6da-39b8debfb226" and password "passWORD1" exists
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb226" is remembered
    And sending empty body
    When PATCH request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb226"
    Then the response status code should be 200
    And user with id "8be90127-9840-4235-a6da-39b8debfb226" should have email "patch-noop@test.com"
    And user with id "8be90127-9840-4235-a6da-39b8debfb226" should have no pending email
    And the password hash of user with id "8be90127-9840-4235-a6da-39b8debfb226" should be unchanged

  Scenario: Resending email to user
    Given I am authenticated as user "resend-own-auth@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" exists
    When POST request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222/resend-confirmation-email"
    Then the response status code should be 200

  Scenario: Resending email to user while he's timed out
    Given I am authenticated as user "resend-own-auth2@test.com" with id "8be90127-9840-4235-a6da-39b8debfb222"
    And user with id "8be90127-9840-4235-a6da-39b8debfb222" exists
    When POST request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222/resend-confirmation-email"
    And POST request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb222/resend-confirmation-email"
    Then the response status code should be 429
    And user should be timed out

  Scenario: Resending email to non-existing user
    Given I am authenticated as user "resend-auth3@test.com"
    When POST request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb221/resend-confirmation-email"
    Then the response status code should be 404
    And the error message should be "User not found"

  Scenario: Confirming user
    Given user with id "8be90127-9840-4235-a6da-39b8debfb223" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb223" has confirmation token "confirmationToken"
    And confirming user with token "confirmationToken"
    When PATCH request is send to "/api/users/confirm"
    Then the response status code should be 200

  Scenario: Confirming user with expired token
    Given confirming user with token "expiredToken"
    When PATCH request is send to "/api/users/confirm"
    Then the response status code should be 404
    And the error message should be "Token not found"

  Scenario: Confirming user with no input
    Given sending empty body
    When PATCH request is send to "/api/users/confirm"
    Then the response status code should be 422
    And violation should be "This value should not be blank."
