import exec from 'k6/execution';

import AuthFlowUtils from '../utils/authFlowUtils.js';
import GraphQLAuthFlowUtils from '../utils/graphQLAuthFlowUtils.js';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';

const scenarioName = 'graphQLConfirmPasswordReset';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const graphQLAuthFlowUtils = new GraphQLAuthFlowUtils(utils);
const authFlowUtils = new AuthFlowUtils(utils);

let users = [];

export function setup() {
  // Every confirmation mail of the new accounts must arrive before the mailbox is emptied: a late one
  // would take a place before the reset mails, which the scenario reads by their position.
  const preparedUsers = insertUsersUtils.prepareUsers({ freshEmails: true });
  mailCatcherUtils.waitForQuietMailbox();
  mailCatcherUtils.clearMessages();

  for (let i = 0; i < preparedUsers.length; i++) {
    authFlowUtils.requestPasswordReset(preparedUsers[i].email);
  }

  const expectedEmails = preparedUsers.length;
  if (!mailCatcherUtils.waitForEmails(expectedEmails, 60)) {
    throw new Error(
      `Only ${mailCatcherUtils.getMessageCount()} of ${expectedEmails} password reset emails arrived`
    );
  }

  mailCatcherUtils.waitForQuietMailbox();

  return { users: preparedUsers };
}

export const options = scenarioUtils.getOptions();

export default async function graphQLConfirmPasswordReset(data) {
  users = data.users;
  const messageNumber = insertUsersUtils.getMessageNumberForProfile(
    exec.scenario.name,
    exec.scenario.iterationInTest
  );
  const wrappedMessageNumber = insertUsersUtils.wrapMessageNumberForUsers(users, messageNumber);
  const user = users[wrappedMessageNumber - 1];

  utils.checkUserIsDefined(user);

  const token = await mailCatcherUtils.getPasswordResetToken(wrappedMessageNumber);

  const newPassword = utils.generateValidPassword();
  const result = graphQLAuthFlowUtils.confirmPasswordReset(token, newPassword);

  utils.checkResponse(
    result.response,
    'graphQL confirm password reset is status 200',
    res => res.status === 200
  );
  utils.checkResponse(
    result.response,
    'graphQL confirm password reset returns empty user payload',
    () =>
      result.body?.data?.confirmPasswordResetUser !== undefined &&
      result.body.data.confirmPasswordResetUser.user === null
  );
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
