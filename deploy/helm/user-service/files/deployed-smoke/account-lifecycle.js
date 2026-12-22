// Write smoke of a TEST deploy (story 15.7): the run creates its own account, confirms it with the token from the mail
// catcher, signs in and deletes the account again, so that nothing is left behind. It never touches an account it did
// not create, and the account is deleted even when a step fails (the `finally` block). Never run it against production.
//   k6 run -e BASE_URL=... -e MAIL_CATCHER_URL=http://mailpit.mail.svc:8025 tests/deployed-smoke/account-lifecycle.js
import { check, fail } from 'k6';
import { Counter } from 'k6/metrics';

import {
  confirm,
  confirmationToken,
  newAccount,
  register,
  removeAccount,
  requireMailCatcher,
  signIn,
} from './account.js';
import { expectStatus, requireBaseUrl } from './common.js';

export const options = {
  vus: 1,
  iterations: 1,
  // An iteration that throws fails no check by itself: the run must also reach its end.
  thresholds: { checks: ['rate==1'], completed_iterations: ['count==1'] },
};

const completed = new Counter('completed_iterations');

export function setup() {
  requireBaseUrl();
  requireMailCatcher();
}

export default function accountLifecycle() {
  const account = newAccount();
  let mayExist = true;
  try {
    const registered = register(account);
    // A refusal (4xx) created nothing; any other answer may have.
    mayExist = registered.status < 400 || registered.status >= 500;
    if (!expectStatus(registered, 201, 'POST /api/users')) {
      fail(`registration answered ${registered.status}`);
    }
    const token = confirmationToken(account.email);
    if (!check(token, { 'the confirmation mail arrived': value => value !== null })) {
      fail(`no confirmation mail for ${account.email}`);
    }
    expectStatus(confirm(token), 200, 'PATCH /api/users/confirm');
    expectStatus(signIn(account), 200, 'POST /api/signin');
    completed.add(1);
  } finally {
    if (mayExist) {
      check(removeAccount(account), { 'the account is deleted': value => value === true });
    }
  }
}
