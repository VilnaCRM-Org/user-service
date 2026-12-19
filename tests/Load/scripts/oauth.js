import { b64encode } from 'k6/encoding';
import http from 'k6/http';

import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';

const scenarioName = 'oauth';

const utils = new Utils();
const config = utils.getConfig();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);

function getJsonHeaderWithBasicAuth(clientId, clientSecret) {
  const credentials = `${clientId}:${clientSecret}`;

  return {
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Basic ${b64encode(credentials)}`,
    },
  };
}

export const options = scenarioUtils.getOptions();

export default function getAccessToken() {
  const grantType = 'client_credentials';
  const { clientID: clientId, clientSecret } = config.endpoints[scenarioName];

  const payload = JSON.stringify({
    grant_type: grantType,
  });

  const response = http.post(
    `${utils.getBaseUrl()}/oauth/token`,
    payload,
    getJsonHeaderWithBasicAuth(clientId, clientSecret)
  );

  utils.checkResponse(response, 'is status 200', res => res.status === 200);
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
