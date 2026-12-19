import exec from 'k6/execution';
import http from 'k6/http';

import SoakUtils from '../utils/soakUtils.js';
import Utils from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);

export const options = soakUtils.getOptions();

export function setup() {
  return { users: soakUtils.seedUsers(Number(utils.getEnv('SOAK_USERS') ?? 20)) };
}

// Renames a user: the profile update is the event of the account notifications. The outbox relay publishes it to
// Kafka, the consumer turns it into a notification and appends it to the outbox, and the relay publishes that to the
// notifications topic: the notification publish flow from end to end.
export default function notificationPublish(data) {
  const user = data.users[exec.scenario.iterationInTest % data.users.length];
  const response = http.patch(
    `${utils.getBaseUsersUrl()}/${user.id}`,
    JSON.stringify({
      initials: utils.generateUserProfile().initials,
      oldPassword: user.password,
    }),
    utils.getMergePatchHeaderWithAuth(user.accessToken)
  );

  utils.checkResponse(response, 'profile update is status 200', res => res.status === 200);
}
