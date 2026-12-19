import exec from 'k6/execution';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import AuthFlowUtils from '../utils/authFlowUtils.js';

const scenarioName = 'resetPassword';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);
const authFlowUtils = new AuthFlowUtils(utils);

let users = [];

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareUsers() };
}

export default function resetPassword(data) {
  users = data.users;
  const user = insertUsersUtils.pickUserForProfile(
    users,
    exec.scenario.name,
    exec.scenario.iterationInTest
  );
  utils.checkUserIsDefined(user);

  const result = authFlowUtils.requestPasswordReset(user.email);
  utils.checkResponse(
    result.response,
    'request password reset is status 204',
    res => res.status === 204
  );
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
