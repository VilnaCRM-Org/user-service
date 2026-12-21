import exec from 'k6/execution';
import http from 'k6/http';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';

const scenarioName = 'graphQLUpdateUser';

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

  const id = utils.getGraphQLIdPrefix() + user.id;
  const mutationName = 'updateUser';
  // Rename only: an e-mail change now needs a sign-in no older than five minutes
  // and is confirmed through a link, which a long load run cannot satisfy.
  const generatedUser = utils.generateUser();

  const mutation = `
     mutation {
        ${mutationName}(
            input: {
                id: "${id}"
                newPassword: "${user.password}"
                initials: "${generatedUser.initials}"
                password: "${user.password}"
            }
        ) {
            user {
                id
            }
        }
    }`;

  const response = http.post(
    utils.getBaseGraphQLUrl(),
    JSON.stringify({ query: mutation }),
    utils.withTags(utils.getJsonHeaderWithAuth(user.accessToken), {
      name: 'graphQLUpdateUser-action',
    })
  );

  utils.checkResponse(
    response,
    'updated user returned',
    res => JSON.parse(res.body).data[mutationName].user.id === `${id}`
  );
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
