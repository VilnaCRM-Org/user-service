import exec from 'k6/execution';
import http from 'k6/http';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import AuthFlowUtils from '../utils/authFlowUtils.js';

const scenarioName = 'deleteUser';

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

export default function deleteUser(data) {
  users = data.users;
  const user = insertUsersUtils.pickUserForProfile(
    users,
    exec.scenario.name,
    exec.scenario.iterationInTest
  );
  utils.checkUserIsDefined(user);

  // The step-up of a sensitive change needs a sign-in no older than five minutes, which a token of
  // the setup would not have for long: every iteration signs in first.
  const signInResult = authFlowUtils.signIn(user.email, user.password, false, {
    name: 'deleteUser-signin',
  });
  utils.checkResponse(
    signInResult.response,
    'sign-in for delete user is status 200',
    res => res.status === 200
  );
  const accessToken = signInResult.body?.access_token;
  if (typeof accessToken !== 'string' || accessToken.length === 0) {
    return;
  }

  const { id } = user;

  const response = http.del(
    `${utils.getBaseUsersUrl()}/${id}`,
    null,
    utils.withTags(utils.getJsonHeaderWithAuth(accessToken), { name: 'deleteUser-action' })
  );

  utils.checkResponse(response, 'is status 204', res => res.status === 204);
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
