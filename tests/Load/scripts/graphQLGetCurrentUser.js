import exec from 'k6/execution';
import http from 'k6/http';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';

const scenarioName = 'graphQLGetCurrentUser';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareCompactUsers() };
}

export default function getCurrentUser(data) {
  const user = insertUsersUtils.pickCompactUserForProfile(
    data.users,
    exec.scenario.name,
    exec.scenario.iterationInTest
  );
  utils.checkUserIsDefined(user);

  const query = `
      query{
          meUser{
              id
          }
      }`;

  const response = http.post(
    utils.getBaseGraphQLUrl(),
    JSON.stringify({ query: query }),
    utils.getJsonHeaderWithAuth(user.accessToken)
  );

  const expectedId = utils.getGraphQLIdPrefix() + user.id;
  utils.checkResponse(
    response,
    'current user returned',
    res => JSON.parse(res.body).data.meUser.id === expectedId
  );
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
