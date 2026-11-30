Feature: User profile photo (avatar)
  In order to be recognised in the CRM
  As a registered user
  I want to upload, replace and remove my profile photo

  Scenario: The owner uploads a JPEG and it is served re-encoded without EXIF data
    Given I am authenticated as user "avatar-jpeg@test.com"
    And I note the number of stored avatars
    When I upload the avatar fixture "photo-with-exif-gps.jpg" for the current user
    Then the response status code should be 200
    And the avatarUrl in the response should be a webp URL
    And the number of stored avatars should have grown by 1
    When I request the avatar URL from the last response
    Then the served avatar should be a 512 x 512 webp image
    And the served avatar should not contain EXIF or GPS metadata
    And the served avatar should have safe delivery headers

  Scenario: A JPEG tagged with an EXIF orientation is accepted and re-encoded
    Given I am authenticated as user "avatar-orientation@test.com"
    When I upload the avatar fixture "photo-orientation-6.jpg" for the current user
    Then the response status code should be 200
    And the avatarUrl in the response should be a webp URL
    When I request the avatar URL from the last response
    Then the served avatar should be a 512 x 512 webp image
    And the served avatar should not contain EXIF or GPS metadata

  Scenario Outline: PNG and WebP images are accepted
    Given I am authenticated as user "<email>"
    When I upload the avatar fixture "<fixture>" for the current user
    Then the response status code should be 200
    And the avatarUrl in the response should be a webp URL
    When I request the avatar URL from the last response
    Then the served avatar should be a 512 x 512 webp image

    Examples:
      | email                | fixture    |
      | avatar-png@test.com  | photo.png  |
      | avatar-webp@test.com | photo.webp |

  Scenario: The avatarUrl is exposed on the user resource
    Given I am authenticated as user "avatar-rest-get@test.com"
    When GET request is send to the current user endpoint
    Then the response status code should be 200
    And the avatarUrl in the response should be null
    When I upload the avatar fixture "photo.png" for the current user
    And GET request is send to the current user endpoint
    Then the response status code should be 200
    And the avatarUrl in the response should be a webp URL

  Scenario: A second upload replaces the first and deletes the old object
    Given I am authenticated as user "avatar-replace@test.com"
    And I upload the avatar fixture "photo.png" for the current user
    And I remember the avatar object of user "avatar-replace@test.com"
    And I note the number of stored avatars
    When I upload the avatar fixture "photo.webp" for the current user
    Then the response status code should be 200
    And the remembered avatar object should be gone
    And the number of stored avatars should be unchanged

  Scenario: An oversized file is rejected and nothing is stored
    Given I am authenticated as user "avatar-big@test.com"
    And I note the number of stored avatars
    When I upload an avatar file of 2097153 bytes for the current user
    Then the response status code should be 422
    And the number of stored avatars should be unchanged

  Scenario Outline: Bad files are rejected with 422 and nothing is stored
    Given I am authenticated as user "<email>"
    And I note the number of stored avatars
    When I upload the avatar fixture "<fixture>" for the current user
    Then the response status code should be 422
    And the number of stored avatars should be unchanged

    Examples:
      | email                 | fixture          |
      | avatar-text@test.com  | not-an-image.txt |
      | avatar-fake@test.com  | fake-image.png   |
      | avatar-gif@test.com   | photo.gif        |
      | avatar-small@test.com | too-small.png    |

  Scenario: A request without a file part is rejected
    Given I am authenticated as user "avatar-nofile@test.com"
    When I send an avatar upload without a file part for the current user
    Then the response status code should be 422

  Scenario: Removal sets avatarUrl to null and deletes the stored object
    Given I am authenticated as user "avatar-remove@test.com"
    And I upload the avatar fixture "photo.png" for the current user
    And I remember the avatar object of user "avatar-remove@test.com"
    When I remove the avatar of the current user
    Then the response status code should be 204
    And the remembered avatar object should be gone
    When GET request is send to the current user endpoint
    Then the avatarUrl in the response should be null

  Scenario: Removing a missing photo is a no-op
    Given I am authenticated as user "avatar-remove-none@test.com"
    When I remove the avatar of the current user
    Then the response status code should be 204

  Scenario: Another user cannot upload or remove a photo
    Given user with email "avatar-victim@test.com" exists
    And I am authenticated as user "avatar-attacker@test.com"
    And I note the number of stored avatars
    When I upload the avatar fixture "photo.png" for user "avatar-victim@test.com"
    Then the response status code should be 403
    And the number of stored avatars should be unchanged
    When I remove the avatar of user "avatar-victim@test.com"
    Then the response status code should be 403

  Scenario: A caller without a token cannot upload or remove a photo
    Given user with email "avatar-anon-target@test.com" exists
    And I note the number of stored avatars
    When I upload the avatar fixture "photo.png" for user "avatar-anon-target@test.com"
    Then the response status code should be 401
    And the number of stored avatars should be unchanged
    When I remove the avatar of user "avatar-anon-target@test.com"
    Then the response status code should be 401

  Scenario: Deleting the user deletes the stored photo
    Given I am authenticated as user "avatar-delete-user@test.com"
    And I upload the avatar fixture "photo.png" for the current user
    And I remember the avatar object of user "avatar-delete-user@test.com"
    When I delete the current user
    Then the remembered avatar object should be gone

  Scenario: Unknown and unsafe avatar keys are not found
    When I request the avatar path "/api/avatars/00000000000000000000000000000000.webp"
    Then the response status code should be 404
    When I request the avatar path "/api/avatars/..%2F..%2Fetc%2Fpasswd"
    Then the response status code should be 404

  Scenario: The photo limiter allows five changes per minute and user
    Given I am authenticated as user "avatar-rate@test.com"
    When I remove the avatar of the current user
    And I remove the avatar of the current user
    And I remove the avatar of the current user
    And I remove the avatar of the current user
    And I remove the avatar of the current user
    Then the response status code should be 204
    When I remove the avatar of the current user
    Then the response status code should be 429

  Scenario: GraphQL exposes avatarUrl and the owner can remove the photo
    Given I am authenticated as user "avatar-graphql@test.com"
    When I query the avatarUrl of the current user via GraphQL
    Then the GraphQL avatarUrl should be null
    When I upload the avatar fixture "photo.png" for the current user
    And I query the avatarUrl of the current user via GraphQL
    Then the GraphQL avatarUrl should be a webp URL
    When I execute GraphQL mutation removeAvatarUser for the current user
    Then the GraphQL avatarUrl should be null

  Scenario: Another user cannot remove a photo through GraphQL
    Given user with email "avatar-gql-victim@test.com" exists
    And I am authenticated as user "avatar-gql-attacker@test.com"
    When I execute GraphQL mutation removeAvatarUser for user "avatar-gql-victim@test.com"
    Then the GraphQL response should contain an error

  Scenario: The GraphQL removal is rate limited like the REST one
    Given I am authenticated as user "avatar-gql-rate@test.com"
    When I execute GraphQL mutation removeAvatarUser for the current user
    And I execute GraphQL mutation removeAvatarUser for the current user
    And I execute GraphQL mutation removeAvatarUser for the current user
    And I execute GraphQL mutation removeAvatarUser for the current user
    And I execute GraphQL mutation removeAvatarUser for the current user
    And I execute GraphQL mutation removeAvatarUser for the current user
    Then the response status code should be 429
