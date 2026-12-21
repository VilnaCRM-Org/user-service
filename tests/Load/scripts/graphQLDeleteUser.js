import exec from 'k6/execution';
import http from 'k6/http';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import AuthFlowUtils from '../utils/authFlowUtils.js';

const scenarioName = 'graphQLDeleteUser';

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
    name: 'graphQLDeleteUser-signin',
  });
  utils.checkResponse(
    signInResult.response,
    'sign-in for graphQL delete user is status 200',
    res => res.status === 200
  );
  const accessToken = signInResult.body?.access_token;
  if (typeof accessToken !== 'string' || accessToken.length === 0) {
    return;
  }

  const id = utils.getGraphQLIdPrefix() + user.id;
  const mutationName = 'deleteUser';

  const mutation = `
     mutation{
        ${mutationName} (input: {id: "${id}"}){
            user {
               id
            }
        }
     }`;

  const response = http.post(
    utils.getBaseGraphQLUrl(),
    JSON.stringify({ query: mutation }),
    utils.withTags(utils.getJsonHeaderWithAuth(accessToken), { name: 'graphQLDeleteUser-action' })
  );

  utils.checkResponse(
    response,
    'deleted user returned',
    res => JSON.parse(res.body).data[mutationName].user.id === `${id}`
  );
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
