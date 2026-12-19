import http from 'k6/http';

import InsertUsersUtils from '../utils/insertUsersUtils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';

const scenarioName = 'graphQLGetSocialIdentities';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);

let users = [];

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareUsers({ withTokens: true }) };
}

export default function getSocialIdentities(data) {
  users = data.users;
  const user = users[utils.getRandomNumber(0, users.length - 1)];
  utils.checkUserIsDefined(user);

  const query = `
        query{
            socialIdentities{
                edges{
                    node{
                        provider
                        createdAt
                        lastUsedAt
                    }
                }
            }
        }`;

  const response = http.post(
    utils.getBaseGraphQLUrl(),
    JSON.stringify({ query: query }),
    utils.getJsonHeaderWithAuth(user.accessToken)
  );

  // The list is scoped to the authenticated caller and never carries the
  // provider account id, so it is an array (empty for users without a linked
  // provider) whose nodes expose only the provider and its timestamps.
  utils.checkResponse(response, 'own social identities returned', res => {
    const body = JSON.parse(res.body);
    const edges = body.data?.socialIdentities?.edges;

    return (
      res.status === 200 &&
      body.errors === undefined &&
      Array.isArray(edges) &&
      edges.every(edge => Object.keys(edge.node).join() === 'provider,createdAt,lastUsedAt')
    );
  });
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
