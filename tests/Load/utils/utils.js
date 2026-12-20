import { check } from 'k6';
import http from 'k6/http';

export function parseJson(response) {
  try {
    return response.json();
  } catch {
    return null;
  }
}

export default class Utils {
  constructor() {
    const config = this.getConfig();
    const host = this.getEnv('API_HOST') ?? config.apiHost;
    const port = this.getEnv('API_PORT') ?? config.apiPort;

    this.baseUrl = `http://${host}:${port}/api`;
    this.baseHttpUrl = this.baseUrl;
    this.baseUsersUrl = `${this.baseUrl}/users`;
    this.baseGraphQLUrl = `${this.baseUrl}/graphql`;
    this.graphQLIdPrefix = '/api/users/';
  }

  getConfig() {
    // `open` works in the init stage only: the first call, made by the constructor there, keeps the result.
    this.config ??= this.loadConfig();

    return this.config;
  }

  loadConfig() {
    try {
      return JSON.parse(open('../config.json'));
    } catch (configError) {
      try {
        return JSON.parse(open('../config.json.dist'));
      } catch (fallbackError) {
        throw new Error(
          `Failed to load configuration from config.json and config.json.dist: ${configError.message}; ${fallbackError.message}`,
          { cause: fallbackError }
        );
      }
    }
  }

  getBaseUrl() {
    return this.baseUrl;
  }

  getBaseHttpUrl() {
    return this.baseHttpUrl;
  }

  getBaseUsersUrl() {
    return this.baseUsersUrl;
  }

  getBaseGraphQLUrl() {
    return this.baseGraphQLUrl;
  }

  getGraphQLIdPrefix() {
    return this.graphQLIdPrefix;
  }

  // Returns the params with the request tags merged over the tags they already carry; no tags: the params as they are.
  withTags(params, tags = {}) {
    if (Object.keys(tags).length === 0) {
      return params;
    }

    return { ...params, tags: { ...(params.tags || {}), ...tags } };
  }

  getJsonHeader() {
    return {
      headers: {
        'Content-Type': 'application/json',
      },
    };
  }

  getJsonHeaderWithAuth(accessToken) {
    return {
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${accessToken}`,
      },
    };
  }

  getEnv(variable) {
    const value = typeof __ENV !== 'undefined' ? __ENV[variable] : undefined;

    if (value === undefined || value === null || value === '' || value === 'undefined') {
      return undefined;
    }

    return value;
  }

  getMergePatchHeader() {
    return {
      headers: {
        'Content-Type': 'application/merge-patch+json',
      },
    };
  }

  getMergePatchHeaderWithAuth(accessToken) {
    return {
      headers: {
        'Content-Type': 'application/merge-patch+json',
        Authorization: `Bearer ${accessToken}`,
      },
    };
  }

  getRandomNumber(min, max) {
    return Math.floor(Math.random() * (max - min + 1)) + min;
  }

  getCLIVariable(variable) {
    return `${__ENV[variable]}`;
  }

  checkUserIsDefined(user) {
    check(user, { 'user is defined': u => u !== undefined });
  }

  generateUser() {
    const email = this.generateUniqueEmail();
    const password = this.generateValidPassword();
    const { initials } = this.generateUserProfile();

    return {
      email,
      password,
      initials,
    };
  }

  generateUserProfile() {
    const firstNames = ['John', 'Jane', 'Mike', 'Sarah', 'David', 'Lisa', 'Robert', 'Emily'];
    const lastNames = [
      'Smith',
      'Johnson',
      'Williams',
      'Brown',
      'Jones',
      'Garcia',
      'Miller',
      'Davis',
    ];
    const firstName = firstNames[Math.floor(Math.random() * firstNames.length)];
    const lastName = lastNames[Math.floor(Math.random() * lastNames.length)];
    const initials = `${firstName}${lastName}`;
    const displayName = `${firstName} ${lastName}`;

    return {
      initials,
      displayName,
    };
  }

  generateValidPassword() {
    const lowercase = 'abcdefghijklmnopqrstuvwxyz';
    const uppercase = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ';
    const numbers = '0123456789';
    const special = '!@#$%^&*';
    const allChars = lowercase + uppercase + numbers + special;

    let password = '';
    password += uppercase.charAt(Math.floor(Math.random() * uppercase.length));
    password += numbers.charAt(Math.floor(Math.random() * numbers.length));
    password += special.charAt(Math.floor(Math.random() * special.length));

    for (let i = 0; i < 57; i++) {
      password += allChars.charAt(Math.floor(Math.random() * allChars.length));
    }

    return password
      .split('')
      .sort(() => Math.random() - 0.5)
      .join('');
  }

  generateUniqueEmail() {
    const vuId = typeof __VU !== 'undefined' ? __VU : 1;
    const iteration = typeof __ITER !== 'undefined' ? __ITER : 0;

    const timestamp = Date.now();
    const microseconds = this.getMicroseconds();

    const randomString1 = Math.random().toString(36).substring(2, 10);
    const randomString2 = Math.random().toString(36).substring(2, 8);
    const processEntropy = this.getProcessEntropy();

    const domains = ['example.com', 'test.org', 'demo.net'];
    const domain = domains[Math.floor(Math.random() * domains.length)];

    const uniqueId = `${vuId}_${iteration}_${timestamp}_${microseconds}_${randomString1}_${randomString2}_${processEntropy}`;

    return `user_${uniqueId}@${domain}`;
  }

  getMicroseconds() {
    return Math.random().toString().replace('.', '').substring(0, 8);
  }

  getProcessEntropy() {
    return Math.floor(Math.random() * 1000000)
      .toString()
      .padStart(6, '0');
  }

  checkResponse(response, checkName, checkFunction) {
    check(response, { [checkName]: res => checkFunction(res) });
  }

  registerUser(user) {
    const payload = JSON.stringify(user);

    return http.post(this.getBaseUsersUrl(), payload, this.getJsonHeader());
  }
}
