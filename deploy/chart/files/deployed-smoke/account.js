// The synthetic account of a smoke run (story 15.7): created, confirmed with the token from the mail catcher and, on
// every path, removed again. The e-mail address is on the reserved domain example.test, so a misrouted mail reaches
// nobody. A run touches only an account that it created.
import http from 'k6/http';
import encoding from 'k6/encoding';
import exec from 'k6/execution';
import { sleep } from 'k6';

import { baseUrl, jsonHeaders, mergePatchHeaders } from './common.js';

const mailCatcher = (__ENV.MAIL_CATCHER_URL || '').replace(/\/+$/, '');
const confirmationLink = /confirm-email\?token=([A-Za-z0-9_-]+)/;
const resetLink = /password-reset\?token=([A-Za-z0-9_-]+)/;
const mailWaitSeconds = 30;
const attempts = 3;
// 64x64 PNG; the service re-encodes it and writes it to the object store.
const picture = encoding.b64decode(
  'iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAACXBIWXMAAA7EAAAOxAGVKw4bAAAAUUlEQVRo3u3PQQkAMAzAwAwqfNKnYo/ChRi4U3dq89PqAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAP73ACKFA3bEofV1AAAAAElFTkSuQmCC'
);

export function requireMailCatcher() {
  if (mailCatcher === '') {
    throw new Error(
      'MAIL_CATCHER_URL is required: the confirmation token is read from the mail catcher of the environment'
    );
  }
}

// Repeats a request that the service may answer later: a rate limit (429), a server error or no answer at all.
function patient(request) {
  let response = request();
  for (let attempt = 1; attempt < attempts; attempt += 1) {
    if (response.status !== 0 && response.status !== 429 && response.status < 500) {
      break;
    }
    sleep(Math.min(Number(response.headers['Retry-After']) || 2 * attempt, 60));
    response = request();
  }
  return response;
}

export function signIn(account) {
  return http.post(
    `${baseUrl}/api/signin`,
    JSON.stringify({ email: account.email, password: account.password }),
    jsonHeaders
  );
}

// The token of the newest mail to the address that carries a link of this kind.
function mailedToken(email, link) {
  for (let second = 0; second < mailWaitSeconds; second += 1) {
    const found = http.get(
      `${mailCatcher}/api/v1/search?query=${encodeURIComponent(`to:${email}`)}`
    );
    const messages = (found.status === 200 ? found.json('messages') : null) || [];
    for (const { ID: id } of messages) {
      const match = link.exec(http.get(`${mailCatcher}/api/v1/message/${id}`).body);
      if (match) {
        return match[1];
      }
    }
    sleep(1);
  }
  return null;
}

export function confirmationToken(email) {
  return mailedToken(email, confirmationLink);
}

export function requestPasswordReset(account) {
  return patient(() =>
    http.post(
      `${baseUrl}/api/reset-password`,
      JSON.stringify({ email: account.email }),
      jsonHeaders
    )
  );
}

export function resetToken(email) {
  return mailedToken(email, resetLink);
}

/** Sets a new password. The account keeps the old one only when the service refused the request. */
export function resetPassword(account, token) {
  const password = `New${account.password}`.slice(0, 40);
  const response = http.post(
    `${baseUrl}/api/reset-password/confirm`,
    JSON.stringify({ token, newPassword: password }),
    jsonHeaders
  );
  if (response.status < 400 || response.status >= 500) {
    account.password = password;
  }
  return response;
}

export function confirm(token) {
  return patient(() =>
    http.patch(`${baseUrl}/api/users/confirm`, JSON.stringify({ token }), mergePatchHeaders)
  );
}

/**
 * Uploads a picture of the account and deletes it again. Both answers need the store of the avatars: an upload that
 * cannot be stored is a 5xx. With the driver `s3` they prove that the web pods may reach the object store.
 */
export function cyclePicture(signedIn) {
  const accessToken = signedIn.json('access_token');
  const url = `${baseUrl}/api/users/${subject(accessToken)}/avatar`;
  const headers = { Accept: 'application/json', Authorization: `Bearer ${accessToken}` };
  const uploaded = http.post(
    url,
    { avatar: http.file(picture, 'avatar.png', 'image/png') },
    { headers }
  );
  return { uploaded, removed: http.del(url, null, { headers }) };
}

export function newAccount() {
  const run = `${Date.now()}-${exec.vu.idInTest}-${Math.floor(Math.random() * 1000000)}`;
  return {
    email: `deployed-smoke-${run}@example.test`,
    password: `Smoke${run.replace(/\D/g, '')}Aa1`.slice(0, 40),
  };
}

export function register(account) {
  return http.post(
    `${baseUrl}/api/users`,
    JSON.stringify({
      email: account.email,
      initials: 'Smoke Test',
      password: account.password,
    }),
    jsonHeaders
  );
}

// The account id is the subject of the access token, so it is known even when the registration answer was lost.
function subject(accessToken) {
  return JSON.parse(encoding.b64decode(accessToken.split('.')[1], 'rawurl', 's')).sub;
}

/**
 * Deletes the account through its own token. An account that cannot sign in yet is confirmed first: a run that failed
 * between the registration and the confirmation leaves nothing behind. When the deletion fails, the address is printed
 * and the answer is false; an account that could not be confirmed is removed later by the `reap` CronJob.
 */
export function removeAccount(account) {
  let signedIn = patient(() => signIn(account));
  if (signedIn.status !== 200) {
    const token = confirmationToken(account.email);
    if (token !== null) {
      confirm(token);
      signedIn = patient(() => signIn(account));
    }
  }
  if (signedIn.status === 200 && signedIn.json('access_token')) {
    const accessToken = signedIn.json('access_token');
    const id = subject(accessToken);
    const deleted = patient(() =>
      http.del(`${baseUrl}/api/users/${id}`, null, {
        headers: { Accept: 'application/json', Authorization: `Bearer ${accessToken}` },
      })
    );
    if (deleted.status === 204) {
      return true;
    }
    console.error(
      `cleanup failed: account ${id} (${account.email}), DELETE answered ${deleted.status}`
    );
    return false;
  }
  console.error(`cleanup failed: ${account.email} cannot sign in (status ${signedIn.status})`);
  return false;
}
