import http from 'k6/http';
import counter from 'k6/x/counter';
import InsertUsersUtils from '../../utils/insertUsersUtils.js';
import ScenarioUtils from '../../utils/scenarioUtils.js';
import Utils from '../../utils/utils.js';
import MailCatcherUtils from '../../utils/mailCatcherUtils.js';

const scenarioName = 'graphQLGetCurrentUser';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);

const users = insertUsersUtils.loadInsertedUsers();

export const options = scenarioUtils.getOptions();

export default function getCurrentUser() {
  const user = users[counter.up() % users.length];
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
