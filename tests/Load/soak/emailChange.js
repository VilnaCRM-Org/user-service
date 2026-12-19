import exec from 'k6/execution';
import http from 'k6/http';

import SoakUtils from '../utils/soakUtils.js';
import Utils from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);

export const options = soakUtils.getOptions();

export function setup() {
  return { users: soakUtils.seedUsers(20) };
}

// Asks for a new address: the flow that writes an outbox row and a mail for each request.
export default function emailChange(data) {
  const user = data.users[exec.scenario.iterationInTest % data.users.length];
  const response = http.patch(
    `${utils.getBaseUsersUrl()}/${user.id}`,
    JSON.stringify({ email: utils.generateUniqueEmail(), oldPassword: user.password }),
    utils.getMergePatchHeaderWithAuth(user.accessToken)
  );
  utils.checkResponse(response, 'email change is status 200', res => res.status === 200);
}
