import http from 'k6/http';

import SoakUtils from '../utils/soakUtils.js';
import Utils from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);

export const options = soakUtils.getOptions();

const brokenQueries = [
  '{ user(id: "/api/users/not-a-uuid") { id } }',
  '{ unknownField }',
  'query {',
  'mutation { signInUser(input: { email: "nobody@example.com", password: "wrong" }) { user { success } } }',
];

// Sends queries that fail on purpose: the error path must not leak memory either.
export default function graphqlErrors() {
  const query = brokenQueries[Math.floor(Math.random() * brokenQueries.length)];
  const response = http.post(
    utils.getBaseGraphQLUrl(),
    JSON.stringify({ query }),
    utils.getJsonHeader()
  );
  utils.checkResponse(
    response,
    'the answer is a handled error (status below 500)',
    res => res.status < 500
  );
}
