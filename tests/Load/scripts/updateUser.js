import exec from 'k6/execution';
import http from 'k6/http';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';

const scenarioName = 'updateUser';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);

let users = [];

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareUsers({ withTokens: true }) };
}

export default function updateUser(data) {
  users = data.users;
  const user = insertUsersUtils.pickUserForProfile(
    users,
    exec.scenario.name,
    exec.scenario.iterationInTest
  );
  utils.checkUserIsDefined(user);

  const { id } = user;
  // Rename only: an e-mail change now needs a sign-in no older than five minutes
  // and is confirmed through a link, which a long load run cannot satisfy.
  const generatedUser = utils.generateUser();
  const password = user.password;

  const payload = JSON.stringify({
    newPassword: password,
    initials: generatedUser.initials,
    oldPassword: password,
  });

  const response = http.patch(
    `${utils.getBaseUsersUrl()}/${id}`,
    payload,
    utils.withTags(utils.getMergePatchHeaderWithAuth(user.accessToken), {
      name: 'updateUser-action',
    })
  );

  utils.checkResponse(response, 'is status 200', res => res.status === 200);
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
