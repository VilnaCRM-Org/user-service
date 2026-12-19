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
  return { users: insertUsersUtils.prepareUsers({ freshEmails: true }) };
}

export default async function confirmUser() {
  const messageNumber = insertUsersUtils.getMessageNumberForProfile(
    exec.scenario.name,
    exec.scenario.iterationInTest
  );

  const token = await mailCatcherUtils.getConfirmationToken(messageNumber);

  const payload = JSON.stringify({
    token,
  });

  const response = await http.patch(
    `${utils.getBaseUsersUrl()}/confirm`,
    payload,
    utils.getMergePatchHeader()
  );

  utils.checkResponse(response, 'is status 200', res => res.status === 200);
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
