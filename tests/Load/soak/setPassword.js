import { check } from 'k6';
import encoding from 'k6/encoding';
import http from 'k6/http';

import SoakFlowUtils from '../utils/soakFlowUtils.js';
import SoakUtils from '../utils/soakUtils.js';
import Utils, { parseJson } from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);
const flows = new SoakFlowUtils(utils);

export const options = soakUtils.getOptions();

// Only an account without a password may set one, and only once: each iteration creates the account by signing in with
// a new social account, sets the first password and signs in with it.
export default function setPassword() {
  const email = utils.generateUniqueEmail();
  const { initiate, callback } = flows.socialSignIn(email);
  check(initiate, { 'social initiate is status 302': res => res.status === 302 });
  if (!check(callback, { 'social sign-up is status 200': res => res.status === 200 })) {
    return;
  }

  const accessToken = parseJson(callback).access_token;
  const userId = JSON.parse(encoding.b64decode(accessToken.split('.')[1], 'rawurl', 's')).sub;
  const password = utils.generateValidPassword();
  const change = flows.mutate(
    'setPasswordUser',
    'setPasswordUserInput',
    { id: `${utils.getGraphQLIdPrefix()}${userId}`, newPassword: password },
    'user { id }',
    accessToken
  );
  check(change, { 'setPassword succeeds': result => result.ok });

  const signIn = http.post(
    `${utils.getBaseUrl()}/signin`,
    JSON.stringify({ email, password, rememberMe: false }),
    utils.getJsonHeader()
  );
  check(signIn, { 'sign-in with the new password is status 200': res => res.status === 200 });
}
