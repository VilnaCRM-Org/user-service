This document outlines the API endpoints in the User Service, as defined in the OpenAPI specification and implemented in the codebase.

## OpenApi specification

You can go [here](https://github.com/VilnaCRM-Org/user-service/blob/main/.github/openapi-spec/spec.yaml), to get our OpenApi specification as a `.yaml` file, and then use [Swagger Editor](https://editor.swagger.io/) to browse it.

If you've set up User Service **locally**, you can check [this URL](https://localhost/api/docs) to see the same OpenApi specification with an interactive interface.

### How to read the documentation

You will see a list of endpoints, and by clicking on them, you can see detailed information about each of them, such as description, available input, and possible responses.

Here is an example:

![screenshot_1714132320565](https://github.com/VilnaCRM-Org/user-service/assets/81823080/cecace37-90f3-4073-ba6e-cd8becd6e872)

You can also send a request, by clicking the `Try it out` button in the upper right corner and providing required input.

### Authorization

To get access to protected resources, click on the `Authorize` button in the upper right corner. After providing the required client credentials you'll be authorized.

Here is how the form looks:

<img src="https://github.com/VilnaCRM-Org/user-service/assets/81823080/214d50d6-61fc-4a43-a04e-c16b40a31581" alt="Description of the image" width="700" height="600">

### Batch registration endpoint

`POST /api/users/batch` (requires `ROLE_SERVICE`) registers up to `USER_BATCH_MAX_SIZE` users per
request (default `100`, published as `maxItems` on the `users` array in the OpenAPI spec). A larger
array is rejected with HTTP 422 and the violation `Batch must not contain more than {max} users`
before any per-entry validation or password hashing runs, as long as the body is within
`REQUEST_BODY_MAX_SIZE_BYTES` (default `65536`); a body above that size is rejected earlier with
HTTP 413 by the request body size listener, before batch validation runs. Split bigger imports into
several requests.

The committed spec (`.github/openapi-spec/spec.yaml`) is a snapshot generated with the default
configuration (`maxItems: 100`). Clients should read the deployment's runtime spec (`/api/docs`) for
the actual limit, which follows `USER_BATCH_MAX_SIZE`.

### Profile photo endpoints

`POST /api/users/{id}/avatar` (multipart, file part `avatar`) uploads or replaces the profile photo
of the authenticated owner and `DELETE /api/users/{id}/avatar` removes it. The photo is exposed as
the nullable `avatarUrl` field of the user (REST and GraphQL); GraphQL also offers the
`removeAvatarUser` mutation. Images are served publicly from `GET /api/avatars/{key}`. See
[User profile photo](user-avatars.md).

### Social OAuth endpoints

The REST API also exposes two public social sign-in endpoints:

- `GET /api/auth/social/{provider}` starts the flow, creates the OAuth state, sets the `oauth_flow_binding` cookie, and redirects the client to the selected provider.
- `GET /api/auth/social/{provider}/callback` validates the callback and returns either access and refresh tokens or a `pending_session_id` when 2FA is enabled.

Social sign-in defaults to enabled in all environments and supports GitHub, Google,
Facebook, and Twitter with configured provider credentials. A deployment can explicitly
set `SOCIAL_OAUTH_ENABLED=false`; the initiation endpoint returns the standard
`unsupported_provider` 400 response. The callback returns it only after valid OAuth
state validation; invalid or mismatched state returns its validation error. Neither
endpoint resolves provider credentials. Local
registration, password sign-in, and token flows remain available.

### Linking social providers to a signed-in account

A signed-in user can attach a social provider to the account, even when the provider
e-mail differs from the account e-mail, list the linked providers and detach one.

1. `POST /api/social-identities/{provider}/link` (Bearer token required, recent sign-in
   required, and a `twoFactorCode` in an optional JSON body when two-factor authentication
   is enabled) returns `{"authorization_url": "..."}` and sets the `oauth_flow_binding`
   cookie. The call is authenticated because a browser redirect cannot carry a Bearer
   header. The user id is stored in the OAuth state, and the cookie binds that state to
   the browser that started the flow. The client then sends the browser to
   `authorization_url`. The session that started the flow is recorded too: if it is
   signed out (or signed out everywhere) before the callback, the link is refused with
   `link_session_ended`.

   **Frontend requirements.** The CRM must call this endpoint with
   `credentials: 'include'` (for `fetch`; `withCredentials: true` for XHR), or the browser
   discards the `Set-Cookie` of the response and the callback fails with `invalid_state`.
   The flow cookie is `SameSite=Lax`, so the CRM and the API must be **same-site** (for
   example `crm.example.com` and `api.example.com`): the cookie then travels on the
   top-level redirect from the provider back to the API callback. A CRM on a different
   registrable domain cannot complete the flow.

2. `GET /api/auth/social/{provider}/callback` finishes a link flow. It attaches the
   provider account to the user recorded in the state, issues **no** tokens and no
   cookie, and answers `302` to
   `FRONTEND_BASE_URL` + `OAUTH_SOCIAL_LINK_REDIRECT_PATH` with
   `?social_link=<result>&provider=<provider>`. `<result>` is `linked` or one of
   `provider_account_already_linked` (the provider account belongs to another user),
   `provider_already_linked` (the user already has that provider),
   `provider_unavailable`,
   `link_session_ended` (also when the user of the flow no longer exists) or `cancelled` (the
   user refused the provider consent screen: the provider sent the browser back with
   `?error=access_denied` and no `code`; any other `error` without a `code` is rejected as `missing_oauth_parameters`; the single-use state
   is consumed and nothing is linked). A successful link also e-mails the account owner a
   "new sign-in method linked" notice, and an unlink e-mails a "sign-in method removed" notice.
   A provider refusal during a **sign-in** flow (no `code`) is still answered with the
   missing-parameters problem response.
   A callback whose state cannot be verified (replayed, expired or missing the flow
   cookie) still answers with the `invalid_state` problem response.
3. GraphQL, owner only:

```graphql
query {
  socialIdentities {
    edges {
      node {
        provider
        createdAt
        lastUsedAt
      }
    }
  }
}

mutation {
  unlinkSocialIdentityUser(input: { provider: "github", twoFactorCode: "123456" }) {
    user {
      success
    }
  }
}
```

The list never exposes the provider account id or a token. Unlinking needs a recent
sign-in and, when two-factor authentication is enabled, a valid `twoFactorCode` (the
same step-up as an e-mail change), and is refused with the stable message "The last way to sign in cannot be
removed. Set a password or link another provider first." when the account has no other
linked provider, no registered passkey and no password its owner knows
(`User::isPasswordKnown()`, which treats a not yet backfilled password state as unknown;
accounts created by social or passkey sign-up start without one). An explicit unlink is remembered: the next
sign-in with that provider account answers `409 social_identity_unlinked` instead of
silently re-attaching it by e-mail. Linking it again from settings clears that memory.
Sign-in auto-links a verified provider e-mail only to an account whose e-mail is confirmed. An account that
was registered but never confirmed is refused with `409 unconfirmed_account_link` and is neither linked nor
confirmed, so a pre-registered account cannot capture a later social sign-in (#468). Its owner confirms the
e-mail and resets the password first; a reset alone does not confirm the account.

### Two-factor status on the User resource

The `User` resource (REST `GET /api/users/{id}`, `GET /api/users`, and the GraphQL `user` and `users`
queries) exposes `twoFactorEnabled` (`Boolean`, nullable in GraphQL). The field is readable by the owner only: it is
resolved when the signed-in user reads their own record and is withheld for every other principal
(omitted in REST, `null` in GraphQL, for example on the `create` mutation response). The owner also receives it in the REST `PUT`/`PATCH` responses and in the GraphQL `update` mutation response; non-owners get it omitted (REST) or `null` (GraphQL). A settings page can read it to choose between "set up 2FA"
and "2FA is on" without calling `setupTwoFactorUser`.

## GraphQL specification

You can go [here](https://github.com/VilnaCRM-Org/user-service/blob/main/.github/graphql-spec/spec), to get our GraphQL specification and then use [GraphQL Playground](https://graphql-kit.com/graphql-voyager/) to browse it.

If you've set up User Service **locally**, you can check [this URL](https://localhost/api/graphql/graphql_playground) to see the same specification with an interactive GraphQL playground interface.

### How to read the documentation

At the right side of the screen, you'll see a tab named `Docs`. There you'll find all the information about available Mutations and Queries.

Here is an example:

<img src="https://github.com/VilnaCRM-Org/user-service/assets/81823080/b995567f-b1ab-4de8-856b-1587122ae09c" alt="Description of the image" width="1100" height="800">

On the left side of the screen, you'll see a place for writing queries, from it you can send the requests.

Learn more about [GraphQl Queries and Mutations](https://graphql.org/learn/queries/).

### Authorization

At the bottom part of the screen, you'll see an `HTTP HEADERS` tab. You can pass your Access Token via the `Authorization` header to get access to protected resources.

Here is an example:

<img src="https://github.com/VilnaCRM-Org/user-service/assets/81823080/b908d54d-e07e-4f90-9048-a0c4c661f974" alt="Description of the image" width="800" height="200">

Learn more about [Developer Guide](developer-guide.md).

### Error codes

Every GraphQL domain, not-found, validation and HTTP-level error carries a stable `extensions.code`
(for example `INVALID_PASSWORD` or `USER_NOT_FOUND`) next to the translated `message`. Branch on
the code, not on the message. See [GraphQL Error Codes](graphql-error-codes.md) for the full list.

### Reading the signed-in user

The `meUser` query returns the user the access token belongs to, so a client does not need to decode the token or call `users(first: 1)`. It takes no arguments and requires a Bearer token or the `__Host-auth_token` cookie.

```graphql
query {
  meUser {
    id
    email
    initials
    confirmed
  }
}
```

`id` is the same IRI (`/api/users/<uuid>`) that `user(id:)` returns. A request without any credentials (no `Authorization` header and no auth cookie) gets HTTP 200 with an authorization error and no user data. A request whose token is invalid or expired is rejected with HTTP 401 by the authenticator before GraphQL runs, and so is a token whose user no longer exists (`Authentication required.`); the resolver's `null` branch is only a defensive guard.

## GraphQL Password Reset Feature

The User Service now provides comprehensive password reset functionality through GraphQL mutations. This feature consists of two mutations that enable secure password recovery workflows.

### requestPasswordResetUser Mutation

Initiates a password reset request for a user by their email address. Sends a password reset token to the user's email.

**GraphQL Mutation:**

```graphql
mutation {
  requestPasswordResetUser(input: { email: "user@example.com" }) {
    user {
      id
      email
    }
  }
}
```

**Security Behavior:**

- Returns null payload for the `user` field (no data leak)
- Does not reveal whether the email exists in the system
- Executes without errors for both existing and non-existing users
- Sends email only to existing users

### confirmPasswordResetUser Mutation

Confirms the password reset using the token received via email and sets a new password.

**GraphQL Mutation:**

```graphql
mutation {
  confirmPasswordResetUser(input: { token: "abc123token", password: "NewSecurePassword123!" }) {
    user {
      id
      email
    }
  }
}
```

**Security Behavior:**

- Returns null payload for the `user` field (no data leak)
- Validates token existence and expiration
- Returns error for invalid or expired tokens
- Does not reveal user information

### Profile changes (`updateUser`, `setPasswordUser`, e-mail change)

`password` (GraphQL) and `oldPassword` (REST PATCH) are optional. What a call needs depends on what it changes:

| Change        | Proof                                                                                                                                                                        |
| ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `initials`    | The authenticated owner session                                                                                                                                              |
| `email`       | A sign-in no older than 5 minutes ("Re-authentication required." otherwise), plus `twoFactorCode` when 2FA is enabled. No password. The change is only requested, see below. |
| `newPassword` | The current password (`password` / `oldPassword`). An account without a known password cannot use this path.                                                                 |

A PATCH with an empty body changes nothing and returns 200; a blank `oldPassword` is still rejected as "should not be blank" (422).

```graphql
mutation {
  updateUser(
    input: { id: "/api/users/018dd6ba-e901-7a8c-b27d-65d122caca6c", initials: "Jonathan" }
  ) {
    user {
      id
      initials
      hasPassword
      pendingEmail
    }
  }
}
```

`User.hasPassword` is `false` for an account created by social sign-in or passkey sign-up until a password is set or reset;
`User.pendingEmail` is the address waiting for confirmation (or `null`). Submitting the account's current
address as the e-mail withdraws a pending change and invalidates its confirmation link.

An e-mail change keeps the old address active. A confirmation link and token go to the **new** address, a notice
with a cancel link and token goes to the **old** address; both expire after 24 hours.

```graphql
mutation {
  confirmEmailChangeUser(input: { token: "token-from-the-new-address" }) {
    user {
      id
    }
  }
}
mutation {
  cancelEmailChangeUser(input: { token: "token-from-the-old-address" }) {
    user {
      id
    }
  }
}
```

A social-only account sets its first password once (a sign-in no older than 5 minutes, plus `twoFactorCode` when 2FA
is enabled). Other sessions are revoked and the "password changed" e-mail is sent. A second call is rejected.

```graphql
mutation {
  setPasswordUser(
    input: { id: "/api/users/018dd6ba-e901-7a8c-b27d-65d122caca6c", newPassword: "Chosen1pass" }
  ) {
    user {
      id
      hasPassword
    }
  }
}
```

### Testing

Both mutations are comprehensively tested with Behat E2E tests covering:

- Successful password reset flow for existing users
- Security behavior for non-existing users
- Valid token confirmation
- Error handling for invalid/expired tokens

See [testing.md](testing.md) for detailed test scenarios.
