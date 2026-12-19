import exec from 'k6/execution';
import http from 'k6/http';

import InsertUsersUtils from '../utils/insertUsersUtils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils, { parseJson } from '../utils/utils.js';

const scenarioName = 'passkeyRegistrationOptions';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);

let users = [];

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareUsers({ withTokens: true }) };
}

export default function passkeyRegistrationOptions(data) {
  users = data.users;
  const user = insertUsersUtils.pickUser(users, exec.scenario.iterationInTest);

  const response = http.post(
    `${utils.getBaseUrl()}/passkeys/register/options`,
    JSON.stringify({}),
    utils.getJsonHeaderWithAuth(user.accessToken)
  );
  const body = parseJson(response);

  utils.checkResponse(
    response,
    'passkey registration options is status 200',
    res => res.status === 200
  );
  utils.checkResponse(
    response,
    'passkey registration options returns challenge',
    () => typeof body?.challenge_id === 'string' && body.challenge_id.length > 0
  );
  utils.checkResponse(
    response,
    'passkey registration options returns discoverable credential policy',
    () =>
      Array.isArray(body?.public_key?.excludeCredentials) &&
      body.public_key.authenticatorSelection?.userVerification === 'required' &&
      body.public_key.authenticatorSelection?.residentKey === 'required'
  );
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
