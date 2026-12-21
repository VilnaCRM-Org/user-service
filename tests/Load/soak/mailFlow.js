import http from 'k6/http';

import SoakUtils from '../utils/soakUtils.js';
import Utils from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);

export const options = soakUtils.getOptions();

export function setup() {
  return { users: soakUtils.seedUsers(20) };
}

// Registers a user and asks for a password reset: every iteration feeds the outbox relay (events) and the mail
// relay (mails), the two workers whose memory the soak driver samples.
export default function mailFlow(data) {
  const registration = utils.registerUser(utils.generateUser());
  utils.checkResponse(registration, 'registration is status 201', res => res.status === 201);

  const user = data.users[Math.floor(Math.random() * data.users.length)];
  const reset = http.post(
    `${utils.getBaseUrl()}/reset-password`,
    JSON.stringify({ email: user.email }),
    utils.getJsonHeader()
  );
  utils.checkResponse(reset, 'password reset request is status 204', res => res.status === 204);
}
