// Read-only smoke of the canary (story 15.7): GET requests only, no account, no state. It is the analysis step of a
// production canary and it is safe to run at any time, any number of times. Any failed check fails the run (exit code 99),
// which fails the AnalysisRun and aborts the Rollout.
//   k6 run -e BASE_URL=http://user-service-web-canary.users.svc:8080 tests/deployed-smoke/read-only.js
import { sleep } from 'k6';

import { expectStatus, get, requireBaseUrl } from './common.js';

export const options = {
  vus: 1,
  iterations: 5,
  thresholds: {
    checks: ['rate==1'],
    http_req_duration: ['p(95)<1000'],
  },
};

export function setup() {
  requireBaseUrl();
}

export default function readOnlySmoke() {
  // Liveness and readiness: the readiness probe answers 204 only when the database, Valkey and Kafka answer.
  expectStatus(get('/healthz'), 200, 'GET /healthz');
  expectStatus(get('/api/health'), 204, 'GET /api/health');
  // A protected collection refuses an anonymous caller: proves that the authentication gate is in front of the handler.
  expectStatus(
    get('/api/users', { headers: { Accept: 'application/json' } }),
    401,
    'GET /api/users without a token'
  );
  sleep(1);
}
