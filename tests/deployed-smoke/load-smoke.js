// Performance smoke of the deployed service (story 15.7): the scenarios `health`, `signin`, `getUser`, `refreshToken` and
// `oauth` with the budget of the smoke profile. It signs in with an account that it creates itself and removes again, and
// asks tokens for the one OAuth client it was given. The request counts stay below the default rate limits of the
// service (5 sign-ins per address and minute, 10 token requests per client and minute, 100 anonymous requests).
//   k6 run -e BASE_URL=http://user-service-web.users.svc:8080 -e MAIL_CATCHER_URL=http://mailpit.mail.svc:8025 \
//     -e OAUTH_CLIENT_ID=... -e OAUTH_CLIENT_SECRET=... tests/deployed-smoke/load-smoke.js
import http, { expectedStatuses, setResponseCallback } from 'k6/http';
import encoding from 'k6/encoding';
import { check, fail, sleep } from 'k6';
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
import {
  baseUrl,
  expectStatus,
  get,
  jsonHeaders,
  requireBaseUrl,
  waitForService,
} from './common.js';

const clientId = __ENV.OAUTH_CLIENT_ID || '';
const clientSecret = __ENV.OAUTH_CLIENT_SECRET || '';

const completed = new Counter('completed_account_iterations');

// The one refusal that a scenario asks for (`GET /api/users` without a token) is no failed request.
setResponseCallback(expectedStatuses({ min: 200, max: 399 }, 401));

export const options = {
  setupTimeout: '2m',
  teardownTimeout: '2m',
  scenarios: {
    health: {
      executor: 'constant-arrival-rate',
      exec: 'health',
      rate: 1,
      timeUnit: '1s',
      duration: '30s',
      preAllocatedVUs: 3,
    },
    account: { executor: 'per-vu-iterations', exec: 'account', vus: 1, iterations: 3 },
  },
  thresholds: {
    checks: ['rate==1'],
    // An iteration that throws or returns early fails no check by itself: all three must reach their end.
    completed_account_iterations: ['count==3'],
    // The error budget: no request of a scenario may fail. Setup and teardown may repeat a request.
    'http_req_failed{scenario:health}': ['rate==0'],
    'http_req_failed{scenario:account}': ['rate==0'],
    'http_req_duration{scenario:health}': ['p(95)<500'],
    'http_req_duration{scenario:account}': ['p(95)<500'],
  },
};

export function setup() {
  requireBaseUrl();
  requireMailCatcher();
  if (clientId === '' || clientSecret === '') {
    throw new Error('OAUTH_CLIENT_ID and OAUTH_CLIENT_SECRET are required');
  }

  waitForService();
  const user = newAccount();
  let ready = false;
  try {
    const registered = register(user);
    const token = registered.status === 201 ? confirmationToken(user.email) : null;
    ready = token !== null && confirm(token).status === 200;
  } finally {
    if (!ready) {
      removeAccount(user);
    }
  }
  if (!ready) {
    fail(`the account ${user.email} could not be prepared`);
  }
  return { user };
}

export function health() {
  expectStatus(get('/healthz'), 200, 'GET /healthz');
  expectStatus(get('/api/health'), 204, 'GET /api/health');
  expectStatus(
    get('/api/users', { headers: { Accept: 'application/json' } }),
    401,
    'GET /api/users without a token'
  );
}

export function account(data) {
  const signedIn = signIn(data.user);
  if (!expectStatus(signedIn, 200, 'POST /api/signin')) {
    return;
  }
  const accessToken = signedIn.json('access_token');
  const id = JSON.parse(encoding.b64decode(accessToken.split('.')[1], 'rawurl', 's')).sub;
  expectStatus(
    get(`/api/users/${id}`, {
      headers: { Accept: 'application/json', Authorization: `Bearer ${accessToken}` },
    }),
    200,
    'GET /api/users/{id}'
  );
  expectStatus(
    http.post(
      `${baseUrl}/api/token`,
      JSON.stringify({ refreshToken: signedIn.json('refresh_token') }),
      jsonHeaders
    ),
    200,
    'POST /api/token'
  );
  const oauth = http.post(
    `${baseUrl}/api/oauth/token`,
    JSON.stringify({ grant_type: 'client_credentials' }),
    {
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Basic ${encoding.b64encode(`${clientId}:${clientSecret}`)}`,
      },
    }
  );
  check(oauth, { 'POST /api/oauth/token answers 200': res => res.status === 200 });
  completed.add(1);
  sleep(1);
}

export function teardown(data) {
  check(removeAccount(data.user), { 'the account is deleted': value => value === true });
}
