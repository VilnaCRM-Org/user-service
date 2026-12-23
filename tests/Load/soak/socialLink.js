import { check } from 'k6';
import http from 'k6/http';

import SoakFlowUtils from '../utils/soakFlowUtils.js';
import SoakUtils from '../utils/soakUtils.js';
import Utils, { parseJson } from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);
const flows = new SoakFlowUtils(utils);

export const options = soakUtils.getOptions();

export function setup() {
  const users = soakUtils.seedUsers(20);
  soakUtils.confirmUsers(users);

  return { users };
}

// The whole life of a linked identity: start the link, complete it through the callback, unlink it (which leaves a
// tombstone) and try to sign in with the unlinked provider account, which the tombstone refuses. The next iteration of
// the same user links the account again, which removes the tombstone.
export default function socialLink(data) {
  const user = flows.ownUser(data.users);
  const start = http.post(
    `${utils.getBaseUrl()}/social-identities/github/link`,
    JSON.stringify({}),
    utils.getJsonHeaderWithAuth(user.accessToken)
  );
  if (!check(start, { 'link start is status 200': res => res.status === 200 })) {
    return;
  }

  const linked = flows.socialCallback(user.email, start, start.json('authorization_url'));
  check(linked, {
    'link callback is status 302': res => res.status === 302,
    'link callback reports the link': res =>
      String(res.headers.Location).includes('social_link=linked&provider=github'),
  });

  const unlink = flows.mutate(
    'unlinkSocialIdentityUser',
    'unlinkSocialIdentityUserInput',
    { provider: 'github' },
    'user { id }',
    user.accessToken
  );
  check(unlink, { 'unlink succeeds': result => result.ok });

  const { initiate, callback } = flows.socialSignIn(user.email);
  check(initiate, { 'social initiate is status 302': res => res.status === 302 });
  check(callback, {
    'the unlinked account is refused with status 409': res => res.status === 409,
    'the refusal names the tombstone': res =>
      parseJson(res)?.error_code === 'social_identity_unlinked',
  });
}
