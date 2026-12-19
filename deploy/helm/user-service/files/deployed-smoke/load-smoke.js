// Performance smoke of the deployed service (story 15.7): a few virtual users for a short time over read-only
// operations, with the budgets of the smoke profile. It creates nothing.
//   k6 run -e BASE_URL=http://user-service-web.users.svc:8080 tests/deployed-smoke/load-smoke.js
import { expectStatus, get, requireBaseUrl } from './common.js';

export const options = {
  vus: 3,
  duration: '30s',
  thresholds: {
    checks: ['rate==1'],
    http_req_duration: ['p(95)<500'],
  },
};

export function setup() {
  requireBaseUrl();
}

export default function loadSmoke() {
  expectStatus(get('/healthz'), 200, 'GET /healthz');
  expectStatus(get('/api/health'), 204, 'GET /api/health');
  expectStatus(
    get('/api/users', { headers: { Accept: 'application/json' } }),
    401,
    'GET /api/users without a token'
  );
}
