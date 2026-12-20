import exec from 'k6/execution';

import AuthFlowUtils from '../utils/authFlowUtils.js';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';

const scenarioName = 'signoutAll';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);
const authFlowUtils = new AuthFlowUtils(utils);

let users = [];

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareUsers({ withTokens: true }) };
}

export default function signOutAllSessions(data) {
  users = data.users;
  const user = insertUsersUtils.pickUser(users, exec.scenario.iterationInTest);

  const signInResult = authFlowUtils.signIn(user.email, user.password, false, {
    name: 'signoutAll-signin',
  });
  utils.checkResponse(
    signInResult.response,
    'sign-in for signout all is status 200',
    res => res.status === 200
  );

  const accessToken = signInResult.body?.access_token;
  if (typeof accessToken !== 'string' || accessToken.length === 0) {
    utils.checkResponse(
      signInResult.response,
      'sign-in returns access token for signout all',
      () => false
    );
    return;
  }

  const signOutAllResult = authFlowUtils.signOutAll(accessToken, { name: 'signoutAll-action' });
  utils.checkResponse(
    signOutAllResult.response,
    'signout all is status 204',
    res => res.status === 204
  );
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
