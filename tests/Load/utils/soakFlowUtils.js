import encoding from 'k6/encoding';
import http from 'k6/http';
import exec from 'k6/execution';

import { parseJson } from './utils.js';

/**
 * Helpers of the soak flows that take several requests: social flows against the provider stand-in of the load-test
 * stack, GraphQL mutations and the accounts that a virtual user owns.
 */
export default class SoakFlowUtils {
  constructor(utils) {
    this.utils = utils;
  }

  // Each virtual user has its own account: two flows never run against the same account at the same time.
  ownUser(users) {
    return users[(exec.vu.idInTest - 1) % users.length];
  }

  /**
   * Starts and completes the sign-in of the GitHub account that has `email`; the code names the account
   * (tests/schemathesis/provider_stub.py). Returns the two responses.
   */
  socialSignIn(email) {
    const initiate = http.get(`${this.utils.getBaseUrl()}/auth/social/github`, {
      redirects: 0,
      jar: new http.CookieJar(),
    });

    return {
      initiate,
      callback: this.socialCallback(email, initiate, initiate.headers.Location),
    };
  }

  // The provider sends the browser back with the code and the state, and the browser keeps the binding cookie.
  socialCallback(email, started, authorizationUrl) {
    const state = /[?&]state=([^&]+)/.exec(String(authorizationUrl));
    const cookie = /__Host-oauth_flow_binding=([^;]+)/.exec(String(started.headers['Set-Cookie']));
    const code = `soak.${encoding.b64encode(email, 'rawurl')}`;

    return http.get(
      `${this.utils.getBaseUrl()}/auth/social/github/callback?code=${code}&state=${state ? state[1] : ''}`,
      {
        redirects: 0,
        jar: new http.CookieJar(),
        headers: { Cookie: `__Host-oauth_flow_binding=${cookie ? cookie[1] : ''}` },
      }
    );
  }

  /**
   * Runs one GraphQL mutation. `ok` is true when the answer is 200, holds no error and holds a payload.
   */
  mutate(name, inputType, input, selection, accessToken) {
    const headers = accessToken
      ? this.utils.getJsonHeaderWithAuth(accessToken)
      : this.utils.getJsonHeader();
    const response = http.post(
      this.utils.getBaseGraphQLUrl(),
      JSON.stringify({
        query: `mutation ($input: ${inputType}!) { ${name}(input: $input) { ${selection} } }`,
        variables: { input },
      }),
      headers
    );
    const body = parseJson(response);
    const ok = response.status === 200 && !body?.errors && Boolean(body?.data?.[name]);

    return { response, ok, errors: body?.errors };
  }
}
