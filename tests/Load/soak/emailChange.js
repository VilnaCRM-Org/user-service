import { check, sleep } from 'k6';
import http from 'k6/http';

import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import SoakFlowUtils from '../utils/soakFlowUtils.js';
import SoakUtils from '../utils/soakUtils.js';
import Utils, { parseJson } from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);
const flows = new SoakFlowUtils(utils);
const mailCatcher = new MailCatcherUtils(utils);
const mailWaitSeconds = 30;
// An iteration waits for its mail, and an idle mail relay claims again only after 5 s. Each virtual user owns an
// account, so enough of both keep the arrival rate of the profile.
const virtualUsers = 60;

export const options = soakUtils.getOptions();
options.scenarios.soak.preAllocatedVUs = virtualUsers;
options.scenarios.soak.maxVUs = virtualUsers;

export function setup() {
  // Mailpit keeps every message of the earlier rounds, and a search slows down with their number.
  mailCatcher.clearMessages();

  return { users: soakUtils.seedUsers(virtualUsers) };
}

// The address and the token of the account of this virtual user: a confirmed change replaces both.
let account = null;

// The token of the `action` link (confirm or cancel) in the mail to `recipient` that names `newEmail`.
function emailChangeToken(recipient, newEmail, action) {
  const link = new RegExp(`/email-change/${action}\\?token=([A-Za-z0-9_-]+)`);
  const query = encodeURIComponent(`to:"${recipient}" "${newEmail}"`);
  for (let waited = 0; waited < mailWaitSeconds; waited += 0.5) {
    const found = http.get(`${mailCatcher.mailUrl}/search?query=${query}`);
    for (const message of parseJson(found)?.messages ?? []) {
      const text = parseJson(http.get(`${mailCatcher.mailUrl}/message/${message.ID}`))?.Text;
      const match = link.exec(String(text));
      if (match) {
        return match[1];
      }
    }
    sleep(0.5);
  }

  return null;
}

function signIn(email, password) {
  const response = http.post(
    `${utils.getBaseUrl()}/signin`,
    JSON.stringify({ email, password, rememberMe: false }),
    utils.getJsonHeader()
  );
  check(response, { 'sign-in is status 200': res => res.status === 200 });

  return parseJson(response)?.access_token;
}

// Requests a new address, then confirms it with the token mailed to the new address, or cancels it with the token mailed
// to the current one, in turn. A confirmed change ends every session, so the account signs in again with the new address.
export default function emailChange(data) {
  const user = flows.ownUser(data.users);
  account ??= { email: user.email, accessToken: user.accessToken };
  const confirm = __ITER % 2 === 0;
  const newEmail = utils.generateUniqueEmail();

  const request = http.patch(
    `${utils.getBaseUsersUrl()}/${user.id}`,
    JSON.stringify({ email: newEmail, oldPassword: user.password }),
    utils.getMergePatchHeaderWithAuth(account.accessToken)
  );
  if (!check(request, { 'email change request is status 200': res => res.status === 200 })) {
    return;
  }

  const action = confirm ? 'confirm' : 'cancel';
  const token = emailChangeToken(confirm ? newEmail : account.email, newEmail, action);
  if (!check(token, { 'the email change mail arrived': value => value !== null })) {
    return;
  }

  const name = confirm ? 'confirmEmailChangeUser' : 'cancelEmailChangeUser';
  const settled = flows.mutate(name, `${name}Input`, { token }, 'user { id }');
  check(settled, { [`email change ${action} succeeds`]: result => result.ok });

  if (confirm && settled.ok) {
    account.email = newEmail;
    account.accessToken = signIn(newEmail, user.password);
  }
}
