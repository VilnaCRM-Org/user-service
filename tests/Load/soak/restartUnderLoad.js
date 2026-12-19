import http from 'k6/http';
import { Counter } from 'k6/metrics';

import SoakUtils from '../utils/soakUtils.js';
import Utils from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);

// A request is lost when it was accepted and then got no answer (reset, end of stream, timeout) or a server error.
// A request that finds the service not yet or no longer listening is refused, not lost: the client may retry it.
const lostRequests = new Counter('lost_requests');
const refusedRequests = new Counter('refused_requests');

export const options = soakUtils.getOptions();
options.thresholds.lost_requests = ['count==0'];
// Requests that find the service down are refused and fail the checks of the soak profile, so the profile's own
// error budget does not apply to this scenario.
delete options.thresholds.checks;
delete options.thresholds.http_req_duration;

export function setup() {
  return { users: soakUtils.seedUsers(10) };
}

export default function restartUnderLoad(data) {
  const user = data.users[Math.floor(Math.random() * data.users.length)];
  const response = http.post(
    `${utils.getBaseUrl()}/signin`,
    JSON.stringify({ email: user.email, password: user.password, rememberMe: false }),
    { ...utils.getJsonHeader(), timeout: '20s' }
  );

  if (response.status === 200) {
    return;
  }
  if (response.status === 0 && String(response.error).includes('connection refused')) {
    refusedRequests.add(1);
    return;
  }
  lostRequests.add(1);
}
