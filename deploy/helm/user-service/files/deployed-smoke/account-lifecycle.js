// Write smoke of a TEST deploy (story 15.7): the run creates its own account, confirms it with the token from the mail
// catcher, signs in and deletes the account again, so that nothing is left behind. It never touches an account it did
// not create, and the account is deleted even when a step fails (the `finally` block). Never run it against production.
//   k6 run -e BASE_URL=... -e MAIL_CATCHER_URL=http://mailpit.mail.svc:8025 tests/deployed-smoke/account-lifecycle.js
// The e-mail address is on the reserved domain example.test, so a misrouted mail reaches nobody.
import http from 'k6/http';
import exec from 'k6/execution';
import { check, fail, sleep } from 'k6';

import { baseUrl, expectStatus, jsonHeaders, mergePatchHeaders, requireBaseUrl } from './common.js';

export const options = {
  vus: 1,
  iterations: 1,
  thresholds: { checks: ['rate==1'] },
};

const mailCatcher = (__ENV.MAIL_CATCHER_URL || '').replace(/\/+$/, '');
const tokenPattern = /confirm-email\?token=([A-Za-z0-9_-]+)/;
const uuidPattern = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/;
const confirmationWaitSeconds = 30;

export function setup() {
  requireBaseUrl();
  if (mailCatcher === '') {
    throw new Error(
      'MAIL_CATCHER_URL is required: the confirmation token is read from the mail catcher of the environment'
    );
  }
}

function confirmationToken(email) {
  for (let second = 0; second < confirmationWaitSeconds; second += 1) {
    const found = http.get(
      `${mailCatcher}/api/v1/search?query=${encodeURIComponent(`to:${email}`)}`
    );
    const messages = found.status === 200 ? found.json('messages') : [];
    if (messages && messages.length > 0) {
      const message = http.get(`${mailCatcher}/api/v1/message/${messages[0].ID}`);
      const match = tokenPattern.exec(message.body);
      if (match) {
        return match[1];
      }
    }
    sleep(1);
  }
  return null;
}

function signIn(email, password) {
  return http.post(`${baseUrl}/api/signin`, JSON.stringify({ email, password }), jsonHeaders);
}

function authorisation(response) {
  const token = response.json('token');
  return token ? { Authorization: `Bearer ${token}` } : {};
}

function deleteAccount(id, email, password) {
  const signedIn = signIn(email, password);
  if (signedIn.status !== 200) {
    return false;
  }
  const params = {
    headers: Object.assign({ Accept: 'application/json' }, authorisation(signedIn)),
  };
  const deleted = http.del(`${baseUrl}/api/users/${id}`, null, params);
  return deleted.status === 204;
}

export default function accountLifecycle() {
  const run = `${Date.now()}-${exec.vu.idInTest}`;
  const email = `deployed-smoke-${run}@example.test`;
  const password = `Smoke${run.replace(/\D/g, '')}Aa1`.slice(0, 40);
  let accountId = null;
  let deleted = false;
  try {
    const registered = http.post(
      `${baseUrl}/api/users`,
      JSON.stringify({ email, initials: 'Smoke Test', password }),
      jsonHeaders
    );
    if (!expectStatus(registered, 201, 'POST /api/users')) {
      fail(`registration answered ${registered.status}`);
    }
    const idMatch = uuidPattern.exec(registered.body);
    accountId = idMatch ? idMatch[0] : null;
    check(accountId, { 'the registration names the account id': id => id !== null });

    const token = confirmationToken(email);
    if (!check(token, { 'the confirmation mail arrived': value => value !== null })) {
      fail(`no confirmation mail for ${email} within ${confirmationWaitSeconds} seconds`);
    }
    expectStatus(
      http.patch(`${baseUrl}/api/users/confirm`, JSON.stringify({ token }), mergePatchHeaders),
      200,
      'PATCH /api/users/confirm'
    );
    expectStatus(signIn(email, password), 200, 'POST /api/signin');
    deleted = accountId !== null && deleteAccount(accountId, email, password);
    check(deleted, { 'the account is deleted': value => value === true });
  } finally {
    if (accountId !== null && !deleted) {
      // A failed step: remove the account anyway. An unconfirmed account cannot sign in; it is the only residue and it
      // is reported by the failed check above.
      deleteAccount(accountId, email, password);
    }
  }
}
