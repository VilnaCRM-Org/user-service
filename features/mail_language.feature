Feature: Language of the mails
  In order to read a mail and the page that its link opens in one language
  As a user
  I want every mail of the service in the language of the request that caused it

  # Sign-up

  Scenario: A sign-up in English gets the confirmation mail in English
    Given creating user with email "lang-en@test.com", initials "name surname", password "passWORD1"
    And with language "en"
    When POST request is send to "/api/users"
    Then the response status code should be 201
    And a mail to "lang-en@test.com" with the subject "VilnaCRM email confirmation" should be ordered in language "en"
    And the link of the mail should open the page "/confirm-email" in language "en"

  Scenario: A sign-up in Ukrainian gets the confirmation mail in Ukrainian
    Given creating user with email "lang-uk@test.com", initials "name surname", password "passWORD1"
    And with language "uk-UA,uk;q=0.9,en;q=0.8"
    When POST request is send to "/api/users"
    Then the response status code should be 201
    And a mail to "lang-uk@test.com" with the subject "Підтвердження електронної пошти у VilnaCRM" should be ordered in language "uk"
    And the link of the mail should open the page "/confirm-email" in language "uk"

  Scenario Outline: A sign-up in a language that the service does not know gets the mail in English
    Given creating user with email "lang-other@test.com", initials "name surname", password "passWORD1"
    And with language "<language>"
    When POST request is send to "/api/users"
    Then the response status code should be 201
    And a mail to "lang-other@test.com" with the subject "VilnaCRM email confirmation" should be ordered in language "en"
    And the link of the mail should open the page "/confirm-email" in language "en"

    Examples:
      | language       |
      | de-DE,de;q=0.9 |
      | *              |
      | uk&lang=xx     |

  Scenario: A sign-up that names no language gets the mail in English
    Given creating user with email "lang-none@test.com", initials "name surname", password "passWORD1"
    When POST request is send to "/api/users"
    Then the response status code should be 201
    And a mail to "lang-none@test.com" with the subject "VilnaCRM email confirmation" should be ordered in language "en"
    And the link of the mail should open the page "/confirm-email" in language "en"

  Scenario: A sign-up through GraphQL gets the mail in the language of the request
    Given I am authenticated as user "lang-gql-auth@test.com"
    And requesting to return user's id and email
    And creating user with email "lang-gql@test.com" initials "name surname" password "passWORD1"
    And with graphql language "uk"
    When graphQL request is send
    Then a mail to "lang-gql@test.com" with the subject "Підтвердження електронної пошти у VilnaCRM" should be ordered in language "uk"
    And the link of the mail should open the page "/confirm-email" in language "uk"

  Scenario: Every user of a batch gets the mail in the language of the request
    Given I am authenticated with role "ROLE_SERVICE"
    And sending a batch of users
    And with user with email "lang-batch1@test.com", initials "name surname", password "passWORD1"
    And with user with email "lang-batch2@test.com", initials "name surname", password "passWORD1"
    And with language "uk"
    When POST request is send to "/api/users/batch"
    Then the response status code should be 201
    And a mail to "lang-batch1@test.com" with the subject "Підтвердження електронної пошти у VilnaCRM" should be ordered in language "uk"
    And the link of the mail should open the page "/confirm-email" in language "uk"
    And a mail to "lang-batch2@test.com" with the subject "Підтвердження електронної пошти у VilnaCRM" should be ordered in language "uk"
    And the link of the mail should open the page "/confirm-email" in language "uk"

  Scenario: A sign-up with a passkey gets the mail in the language of the request
    Given with language "uk"
    And a visitor completed passkey sign-up with email "lang-passkey@test.com"
    Then a mail to "lang-passkey@test.com" with the subject "Підтвердження електронної пошти у VilnaCRM" should be ordered in language "uk"
    And the link of the mail should open the page "/confirm-email" in language "uk"

  Scenario: A repeated confirmation mail is in the language of the request that asks for it
    Given I am authenticated as user "lang-resend@test.com" with id "8be90127-9840-4235-a6da-39b8debfb671"
    And user with id "8be90127-9840-4235-a6da-39b8debfb671" exists
    And with language "uk"
    When POST request is send to "/api/users/8be90127-9840-4235-a6da-39b8debfb671/resend-confirmation-email"
    Then the response status code should be 200
    And a mail to "lang-resend@test.com" with the subject "Підтвердження електронної пошти у VilnaCRM" should be ordered in language "uk"
    And the link of the mail should open the page "/confirm-email" in language "uk"

  # Password reset

  Scenario Outline: The mail of a password reset is in the language of the request
    Given user with email "lang-reset@test.com" exists
    And requesting password reset for email "lang-reset@test.com"
    And with language "<asked>"
    When POST request is send to "/api/reset-password"
    Then the response status code should be 204
    And a mail to "lang-reset@test.com" with the subject "<subject>" should be ordered in language "<language>"
    And the link of the mail should open the page "/password-reset" in language "<language>"

    Examples:
      | asked | language | subject                     |
      | en    | en       | VilnaCRM Password Reset     |
      | uk    | uk       | Відновлення пароля VilnaCRM |
      | de    | en       | VilnaCRM Password Reset     |

  Scenario Outline: The notice after a password reset is in the language of the request
    Given user with email "lang-reset-done@test.com" exists
    And password reset token exists for user "lang-reset-done@test.com"
    And confirming password reset with valid token and password "newPassWORD1"
    And with language "<language>"
    When POST request is send to "/api/reset-password/confirm"
    Then the response status code should be 204
    And a mail to "lang-reset-done@test.com" with the subject "<subject>" should be ordered in language "<language>"

    Examples:
      | language | subject                     |
      | en       | Password Reset Confirmed    |
      | uk       | Скидання пароля підтверджено |

  # E-mail change

  Scenario Outline: Both mails of an e-mail change are in the language of the request
    Given I am authenticated as user "lang-change@test.com" with id "8be90127-9840-4235-a6da-39b8debfb672"
    And user with id "8be90127-9840-4235-a6da-39b8debfb672" exists without a known password
    And user with id "8be90127-9840-4235-a6da-39b8debfb672" is confirmed
    And user "lang-change@test.com" has completed high-trust re-auth within 5 minutes
    And requesting to return user's id
    And updating user with id "8be90127-9840-4235-a6da-39b8debfb672" to new email "lang-change-new@test.com" without password
    And with graphql language "<asked>"
    When graphQL request is send
    Then a mail to "lang-change-new@test.com" with the subject "<confirmation>" should be ordered in language "<language>"
    And the link of the mail should open the page "/email-change/confirm" in language "<language>"
    And a mail to "lang-change@test.com" with the subject "<notice>" should be ordered in language "<language>"
    And the link of the mail should open the page "/email-change/cancel" in language "<language>"

    Examples:
      | asked | language | confirmation                               | notice                           |
      | en    | en       | Confirm your new VilnaCRM email address    | Email change requested           |
      | uk    | uk       | Підтвердьте нову електронну адресу VilnaCRM | Запит на зміну електронної адреси |
      | de    | en       | Confirm your new VilnaCRM email address    | Email change requested           |

  Scenario Outline: The notice after an e-mail change is in the language of the request
    Given I am authenticated as user "lang-changed@test.com" with id "8be90127-9840-4235-a6da-39b8debfb673"
    And user with id "8be90127-9840-4235-a6da-39b8debfb673" and password "passWORD1" exists
    And user with id "8be90127-9840-4235-a6da-39b8debfb673" has a pending email change to "lang-changed-new@test.com" with confirmation token "confirm-token-673" and cancellation token "cancel-token-673"
    And confirming email change with token "confirm-token-673" via graphQL
    And with graphql language "<language>"
    When graphQL request is send
    Then a mail to "lang-changed@test.com" with the subject "<subject>" should be ordered in language "<language>"

    Examples:
      | language | subject                  |
      | en       | Email address changed    |
      | uk       | Електронну адресу змінено |
