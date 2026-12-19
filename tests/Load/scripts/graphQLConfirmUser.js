import http from 'k6/http';
import exec from 'k6/execution';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import InsertUsersUtils from '../utils/insertUsersUtils.js';

const scenarioName = 'graphQLConfirmUser';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);

let users = [];

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareUsers({ withTokens: true, freshEmails: true }) };
}

export default async function confirmUser(data) {
  users = data.users;
  const messageNumber = insertUsersUtils.getMessageNumberForProfile(
    exec.scenario.name,
    exec.scenario.iterationInTest
  );
  const user = users[(messageNumber - 1) % users.length];
  utils.checkUserIsDefined(user);
  const mutationName = 'confirmUser';

  const token = await mailCatcherUtils.getConfirmationToken(messageNumber);

  const mutation = `
     mutation {
        ${mutationName}(input: { token: "${token}" }) {
            user {
               id
            }
        }
     }`;

  const response = http.post(
    utils.getBaseGraphQLUrl(),
    JSON.stringify({ query: mutation }),
    utils.getJsonHeaderWithAuth(user.accessToken)
  );

  utils.checkResponse(
    response,
    'confirmed user returned',
    res => JSON.parse(res.body).data[mutationName].user.id !== undefined
  );
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
