import http from 'k6/http';

import Utils from '../utils/utils.js';
import SoakUtils from '../utils/soakUtils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);

export const options = soakUtils.getOptions();

export function setup() {
  return { users: soakUtils.seedUsers(20) };
}

// Starts the social sign-in and the link of an identity: the flows that keep state between two requests.
export default function socialLink(data) {
  const user = data.users[Math.floor(Math.random() * data.users.length)];
  const initiate = http.get(`${utils.getBaseUrl()}/auth/social/github`, { redirects: 0 });
  utils.checkResponse(
    initiate,
    'social initiate answers without a server error',
    res => res.status < 500
  );

  const link = http.post(
    `${utils.getBaseUrl()}/social-identities/github/link`,
    JSON.stringify({}),
    utils.getJsonHeaderWithAuth(user.accessToken)
  );
  utils.checkResponse(link, 'social link answers without a server error', res => res.status < 500);
}
