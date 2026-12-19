import exec from 'k6/execution';
import http from 'k6/http';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';

const scenarioName = 'graphQLResendEmailToUser';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);

let users = [];

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareUsers({ withTokens: true }) };
}

export default function resendEmail(data) {
  users = data.users;
  const user = insertUsersUtils.pickUserForProfile(
    users,
    exec.scenario.name,
    exec.scenario.iterationInTest
  );
  utils.checkUserIsDefined(user);

  const id = utils.getGraphQLIdPrefix() + user.id;
  const mutationName = 'resendEmailToUser';

  const mutation = `
     mutation{
        ${mutationName}(input:{id:"${id}"}){
            user{
                id
            }
        }
     }`;

  const response = http.post(
    utils.getBaseGraphQLUrl(),
    JSON.stringify({ query: mutation }),
    utils.getJsonHeaderWithAuth(user.accessToken)
  );

  const parsed = JSON.parse(response.body);
  const mutationResult = parsed?.data?.[mutationName]?.user?.id === `${id}`;
  const rateLimited =
    response.status === 429 ||
    parsed?.errors?.some(error => error?.message?.includes('Cannot send new email'));

  utils.checkResponse(
    response,
    'user returned or rate limited',
    () => mutationResult || rateLimited
  );
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
