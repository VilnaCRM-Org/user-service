import exec from 'k6/execution';

import GraphQLAuthFlowUtils from '../utils/graphQLAuthFlowUtils.js';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import TotpUtils from '../utils/totpUtils.js';
import Utils from '../utils/utils.js';

const scenarioName = 'graphQLRegenerateRecoveryCodes';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);
const graphQLAuthFlowUtils = new GraphQLAuthFlowUtils(utils);
const totpUtils = new TotpUtils();

let users = [];

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareUsers({ withTokens: true, confirmed: true }) };
}

function confirmWithCandidateCodes(accessToken, secret) {
  const candidateCodes = totpUtils.generateCandidateCodes(secret);
  let lastAttempt = graphQLAuthFlowUtils.confirmTwoFactor(accessToken, candidateCodes[0]);

  if (graphQLAuthFlowUtils.hasConfirmedTwoFactor(lastAttempt)) {
    return lastAttempt;
  }

  for (let index = 1; index < candidateCodes.length; index += 1) {
    lastAttempt = graphQLAuthFlowUtils.confirmTwoFactor(accessToken, candidateCodes[index]);
    if (graphQLAuthFlowUtils.hasConfirmedTwoFactor(lastAttempt)) {
      return lastAttempt;
    }
  }

  return lastAttempt;
}

export default function graphQLRegenerateRecoveryCodes(data) {
  users = data.users;
  const user = insertUsersUtils.pickUserForProfile(
    users,
    exec.scenario.name,
    exec.scenario.iterationInTest
  );

  const signInResult = graphQLAuthFlowUtils.signIn(user.email, user.password);
  utils.checkResponse(
    signInResult.response,
    'sign-in for graphQL regenerate recovery codes is status 200',
    res => res.status === 200
  );

  const accessToken = signInResult.body?.data?.signInUser?.user?.accessToken;
  if (typeof accessToken !== 'string' || accessToken.length === 0) {
    utils.checkResponse(
      signInResult.response,
      'sign-in returns access token for graphQL regenerate recovery codes',
      () => false
    );
    return;
  }

  const setupResult = graphQLAuthFlowUtils.setupTwoFactor(accessToken);
  utils.checkResponse(
    setupResult.response,
    'setup 2fa before graphQL regenerate recovery codes is status 200',
    res => res.status === 200
  );

  const secret = setupResult.body?.data?.setupTwoFactorUser?.user?.secret;
  if (typeof secret !== 'string' || secret.length === 0) {
    utils.checkResponse(
      setupResult.response,
      'setup 2fa returns secret for graphQL regenerate recovery codes',
      () => false
    );
    return;
  }

  const confirmResult = confirmWithCandidateCodes(accessToken, secret);
  utils.checkResponse(
    confirmResult.response,
    'confirm 2fa before graphQL regenerate recovery codes is status 200',
    res => res.status === 200
  );

  const recoveryCodes = confirmResult.body?.data?.confirmTwoFactorUser?.user?.recoveryCodes;
  if (!Array.isArray(recoveryCodes) || recoveryCodes.length === 0) {
    utils.checkResponse(
      confirmResult.response,
      'confirm 2fa returns recovery codes for graphQL regenerate recovery codes',
      () => false
    );
    return;
  }

  const regenResult = graphQLAuthFlowUtils.regenerateRecoveryCodes(accessToken);
  utils.checkResponse(
    regenResult.response,
    'graphQL regenerate recovery codes is status 200',
    res => res.status === 200
  );
  utils.checkResponse(regenResult.response, 'graphQL regenerate recovery codes returns codes', () =>
    Array.isArray(regenResult.body?.data?.regenerateRecoveryCodesUser?.user?.recoveryCodes)
  );
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
