// Smoke of the deployed site from outside, over its public address: `make test-deployed-smoke`. It holds no secret and
// creates nothing. The sign-in and the token endpoints get credentials that cannot exist, so a healthy service refuses
// them with 400 or 401; an endpoint that is broken, not routed or cut off from its database answers something else.
// With READ_ONLY=1 (production) only the GET requests run.
//   k6 run -e BASE_URL=https://api.vilnacrmtest.com tests/deployed-smoke/public.js
import http, { expectedStatuses, setResponseCallback } from 'k6/http';
import { check } from 'k6';

import { baseUrl, expectStatus, get, jsonHeaders, requireBaseUrl } from './common.js';

const readOnly = __ENV.READ_ONLY === '1';

// A refusal that a request asks for is no failed request.
setResponseCallback(expectedStatuses({ min: 200, max: 299 }, 400, 401));

const steady = {
  executor: 'constant-arrival-rate',
  exec: 'reads',
  rate: 1,
  timeUnit: '2s',
  duration: '40s',
  preAllocatedVUs: 3,
};
// Three rounds stay below the limits of one client address (10 token requests and 10 sign-ins a minute).
const refusalRounds = { executor: 'per-vu-iterations', exec: 'refusals', vus: 1, iterations: 3 };

export const options = {
  scenarios: readOnly ? { steady } : { steady, refusals: refusalRounds },
  thresholds: {
    checks: ['rate==1'],
    // The error budget: none of the few requests may fail.
    http_req_failed: ['rate==0'],
    // Over the internet and the gateway; the budget inside the cluster is 500 ms (load-smoke.js).
    'http_req_duration{scenario:steady}': ['p(95)<1000'],
    // Without a request a threshold passes, so the number of rounds is one of its own.
    'iterations{scenario:steady}': ['count>=20'],
    ...(readOnly
      ? {}
      : {
          'http_req_duration{scenario:refusals}': ['p(95)<1500'],
          'iterations{scenario:refusals}': ['count==3'],
        }),
  },
};

export function setup() {
  requireBaseUrl();
  if (!baseUrl.startsWith('https://') && __ENV.ALLOW_HTTP !== '1') {
    throw new Error('BASE_URL must be an https address');
  }
}

export function reads() {
  // 204 only when the database and Valkey answer and the key files are readable.
  expectStatus(get('/api/health'), 204, 'GET /api/health');
  expectStatus(
    get('/api/users', { headers: { Accept: 'application/json' } }),
    401,
    'GET /api/users without a token'
  );
}

// A refusal is a document of the service itself: a gateway that answers in its place has another one.
function refused(path, body, statuses) {
  const response = http.post(`${baseUrl}${path}`, JSON.stringify(body), jsonHeaders);
  check(response, {
    [`POST ${path} refuses unknown credentials`]: r => statuses.includes(r.status),
    [`POST ${path} answers in JSON`]: r =>
      String(r.headers['Content-Type'] || '').includes('json') && r.body !== '',
  });
}

export function refusals() {
  const nobody = `deployed-smoke-nobody-${Date.now()}@example.test`;
  refused('/api/signin', { email: nobody, password: 'Nobody-Has-This-1' }, [401]);
  refused('/api/token', { refreshToken: 'not-a-refresh-token' }, [401]);
  refused(
    '/api/oauth/token',
    {
      grant_type: 'client_credentials',
      client_id: 'deployed-smoke-nobody',
      client_secret: 'not-a-secret',
    },
    [401]
  );
}
