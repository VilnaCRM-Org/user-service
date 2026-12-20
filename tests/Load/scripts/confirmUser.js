import http from 'k6/http';
import exec from 'k6/execution';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import InsertUsersUtils from '../utils/insertUsersUtils.js';

const scenarioName = 'confirmUser';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);

export const options = scenarioUtils.getOptions();

export function setup() {
  const users = insertUsersUtils.prepareUsers({ freshEmails: true });

  // The tokens are read here, once: the measured iterations send the request under test only.
  return { users, tokens: mailCatcherUtils.getConfirmationTokens(users.length) };
}

export default function confirmUser(data) {
  const messageNumber = insertUsersUtils.getMessageNumberForProfile(
    exec.scenario.name,
    exec.scenario.iterationInTest
  );

  const token = data.tokens[messageNumber - 1];

  const payload = JSON.stringify({
    token,
  });

  const response = http.patch(
    `${utils.getBaseUsersUrl()}/confirm`,
    payload,
    utils.getMergePatchHeader()
  );

  utils.checkResponse(response, 'is status 200', res => res.status === 200);
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
