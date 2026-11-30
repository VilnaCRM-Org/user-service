# Epic and story (#525)

## Story 1: owner reads twoFactorEnabled

As the signed-in owner I read `twoFactorEnabled` on my own user so that the 2FA settings card
renders the right state without calling a mutation.

| AC                                                                             | Test                                                                                                                      |
| ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- |
| Owner gets value matching stored state, before/after enable and disable (REST) | `features/user_two_factor_enabled.feature` REST scenarios (off, on, cycle, collection)                                    |
| Same via GraphQL `user` and `users`                                            | `features/user_two_factor_enabled.feature` GraphQL scenarios                                                              |
| Another user cannot read the field                                             | REST 403 without the field; GraphQL authorization error; `create` mutation response returns null without errors           |
| Specs regenerated and contract tests pass                                      | `.github/*-spec` updated; `UserReturnedResponseFactoryTest`, `UserUpdatedResponseFactoryTest`, `UsersReturnedFactoryTest` |
