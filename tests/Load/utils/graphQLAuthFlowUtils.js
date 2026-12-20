import http from 'k6/http';

export default class GraphQLAuthFlowUtils {
  constructor(utils) {
    this.utils = utils;
  }

  signIn(email, password, tags = {}) {
    const mutation = `mutation { signInUser(input: { email: "${email}", password: "${password}" }) { user { success twoFactorEnabled accessToken refreshToken pendingSessionId } } }`;

    return this.post(mutation, tags);
  }

  completeTwoFactor(pendingSessionId, twoFactorCode) {
    const mutation = `mutation { completeTwoFactorUser(input: { pendingSessionId: "${pendingSessionId}", twoFactorCode: "${twoFactorCode}" }) { user { success twoFactorEnabled accessToken refreshToken recoveryCodesRemaining warning } } }`;

    return this.post(mutation);
  }

  refreshToken(refreshToken) {
    const mutation = `mutation { refreshTokenUser(input: { refreshToken: "${refreshToken}" }) { user { success accessToken refreshToken } } }`;

    return this.post(mutation);
  }

  setupTwoFactor(accessToken) {
    const mutation = `mutation { setupTwoFactorUser(input: {}) { user { success otpauthUri secret } } }`;

    return this.postWithAuth(mutation, accessToken);
  }

  confirmTwoFactor(accessToken, twoFactorCode) {
    const mutation = `mutation { confirmTwoFactorUser(input: { twoFactorCode: "${twoFactorCode}" }) { user { success recoveryCodes } } }`;

    return this.postWithAuth(mutation, accessToken);
  }

  hasConfirmedTwoFactor(result) {
    const recoveryCodes = result?.body?.data?.confirmTwoFactorUser?.user?.recoveryCodes;

    return Array.isArray(recoveryCodes) && recoveryCodes.length > 0;
  }

  disableTwoFactor(accessToken, twoFactorCode) {
    const mutation = `mutation { disableTwoFactorUser(input: { twoFactorCode: "${twoFactorCode}" }) { user { success } } }`;

    return this.postWithAuth(mutation, accessToken);
  }

  regenerateRecoveryCodes(accessToken) {
    const mutation = `mutation { regenerateRecoveryCodesUser(input: {}) { user { success recoveryCodes } } }`;

    return this.postWithAuth(mutation, accessToken);
  }

  signOut(accessToken, tags = {}) {
    const mutation = `mutation { signOutUser(input: {}) { user { success } } }`;

    return this.postWithAuth(mutation, accessToken, tags);
  }

  signOutAll(accessToken, tags = {}) {
    const mutation = `mutation { signOutAllUser(input: {}) { user { success } } }`;

    return this.postWithAuth(mutation, accessToken, tags);
  }

  requestPasswordReset(email) {
    const mutation = `mutation { requestPasswordResetUser(input: { email: "${email}" }) { user { id } } }`;

    return this.post(mutation);
  }

  confirmPasswordReset(token, newPassword) {
    const mutation = `mutation { confirmPasswordResetUser(input: { token: "${token}", newPassword: "${newPassword}" }) { user { id } } }`;

    return this.post(mutation);
  }

  post(mutation, tags = {}) {
    const response = http.post(
      this.utils.getBaseGraphQLUrl(),
      JSON.stringify({ query: mutation }),
      this.utils.withTags(this.utils.getJsonHeader(), tags)
    );

    return {
      response,
      body: this.parseBody(response),
    };
  }

  postWithAuth(mutation, accessToken, tags = {}) {
    const response = http.post(
      this.utils.getBaseGraphQLUrl(),
      JSON.stringify({ query: mutation }),
      this.utils.withTags(this.utils.getJsonHeaderWithAuth(accessToken), tags)
    );

    return {
      response,
      body: this.parseBody(response),
    };
  }

  parseBody(response) {
    if (typeof response.body !== 'string' || response.body === '') {
      return null;
    }

    try {
      return JSON.parse(response.body);
    } catch {
      return null;
    }
  }
}
