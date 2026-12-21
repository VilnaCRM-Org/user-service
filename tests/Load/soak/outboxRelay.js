import http from 'k6/http';

import SoakUtils from '../utils/soakUtils.js';
import Utils from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);
const batchSize = Number(utils.getEnv('SOAK_BATCH_SIZE') ?? 2);

export const options = soakUtils.getOptions();

export function setup() {
  const serviceToken = utils.getEnv('serviceToken');
  if (serviceToken === undefined) {
    throw new Error('The outboxRelay soak scenario needs the serviceToken environment variable');
  }

  return { serviceToken };
}

// Registers a batch of users with the service token: one request writes one outbox row per user in a single
// transaction, which keeps the outbox relay publishing to Kafka without any other worker in the way.
export default function outboxRelay(data) {
  const users = [];
  for (let index = 0; index < batchSize; index++) {
    users.push(utils.generateUser());
  }

  const response = http.post(
    `${utils.getBaseUsersUrl()}/batch`,
    JSON.stringify({ users }),
    utils.getJsonHeaderWithAuth(data.serviceToken)
  );

  utils.checkResponse(response, 'batch registration is status 201', res => res.status === 201);
}
