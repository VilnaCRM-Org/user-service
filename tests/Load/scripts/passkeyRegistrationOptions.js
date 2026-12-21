import exec from 'k6/execution';
import http from 'k6/http';

import AuthFlowUtils from '../utils/authFlowUtils.js';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils, { parseJson } from '../utils/utils.js';

const scenarioName = 'passkeyRegistrationOptions';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);
const authFlowUtils = new AuthFlowUtils(utils);

let users = [];

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareUsers({ withTokens: true, confirmed: true }) };
}

export default function passkeyRegistrationOptions(data) {
  users = data.users;
  const user = insertUsersUtils.pickUser(users, exec.scenario.iterationInTest);

  // The step-up of a sensitive change needs a sign-in no older than five minutes, which a token of
  // the setup would not have for long: every iteration signs in first.
  const signInResult = authFlowUtils.signIn(user.email, user.password);
  utils.checkResponse(
    signInResult.response,
    'sign-in for passkey registration options is status 200',
    res => res.status === 200
  );
  const accessToken = signInResult.body?.access_token;
  if (typeof accessToken !== 'string' || accessToken.length === 0) {
    return;
  }

  const response = http.post(
    `${utils.getBaseUrl()}/passkeys/register/options`,
    JSON.stringify({}),
    utils.getJsonHeaderWithAuth(accessToken)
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
