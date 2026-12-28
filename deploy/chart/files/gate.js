// The gate after a sync (templates/_extras.tpl, service.gate). A service owns this file: keep the
// paths in step with its API. Read mode sends GET only; write mode also creates one record.
import http from 'k6/http';
import { check } from 'k6';

const url = __ENV.BASE_URL;
const writes = __ENV.WRITES === 'true';
const resources = `${url}/api/example_api_resources`;
const json = { headers: { 'Content-Type': 'application/json' } };

export const options = {
  vus: 1,
  iterations: 1,
  thresholds: {
    checks: ['rate==1'],
    http_req_failed: ['rate==0'],
    http_req_duration: [`p(95)<${__ENV.MAX_P95_MS}`],
  },
};

// A body that is not JSON fails the check that reads it, not the whole script.
function body(response) {
  try {
    return response.json() ?? {};
  } catch {
    return {};
  }
}

// There is no delete operation: the records stay, and the prefix marks them as made by the gate.
function roundTrip() {
  const name = `verify-${Date.now()}`;
  const payload = JSON.stringify({ name, description: 'post-sync gate' });
  const created = http.post(resources, payload, json);
  const id = body(created).id;
  check(created, { 'REST creates': r => r.status === 201 && Boolean(id) });

  const read = http.get(`${resources}/${id}`, { tags: { name: 'read-by-id' } });
  check(read, { 'REST reads by id': r => r.status === 200 && body(r).name === name });

  const query = 'query($id: ID!) { exampleApiResource(id: $id) { name } }';
  const graphql = JSON.stringify({ query, variables: { id } });
  check(http.post(`${url}/api/graphql`, graphql, json), {
    'GraphQL reads it back': r => body(r).data?.exampleApiResource?.name === name,
  });
}

export default function gate() {
  check(http.get(`${url}/ping`), { 'ping answers pong': r => r.body === 'pong' });
  check(http.get(`${url}/api/health`), { 'the service is healthy': r => r.status === 204 });
  if (writes) {
    roundTrip();
  }
  check(http.get(resources), { 'REST lists': r => r.status === 200 && Array.isArray(body(r)) });
}
