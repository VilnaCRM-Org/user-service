// Helpers shared by the deployed smoke scripts (story 15.7). The scripts run in k6 against a deployed service:
// BASE_URL is the Service to test, never a production address that a person typed.
import http from 'k6/http';
import { check, sleep } from 'k6';

export const baseUrl = (__ENV.BASE_URL || '').replace(/\/+$/, '');

export function requireBaseUrl() {
  if (baseUrl === '') {
    throw new Error('BASE_URL is required, for example http://user-service-web.users.svc:8080');
  }
}

export const jsonHeaders = {
  headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
};

export const mergePatchHeaders = {
  headers: { 'Content-Type': 'application/merge-patch+json', Accept: 'application/json' },
};

// A GET that is read-only by construction: this is the only function the read-only scripts call.
export function get(path, params) {
  return http.get(`${baseUrl}${path}`, params);
}

// check() with a label that names the request, so that a failed run says which check failed.
export function expectStatus(response, status, label) {
  return check(response, { [`${label} answers ${status}`]: r => r.status === status });
}

// The network policies of the cluster let a new pod in only a moment after its start: until then every connection is refused.
export function waitForService() {
  for (let attempt = 0; attempt < 30; attempt += 1) {
    if (get('/api/health').status === 204) {
      return;
    }
    sleep(1);
  }
  throw new Error(`${baseUrl}/api/health did not answer 204 within 30 s`);
}
