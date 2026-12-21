import { sleep } from 'k6';
import http from 'k6/http';

import MailCatcherUtils from './mailCatcherUtils.js';

export default class InsertUsersUtils {
  constructor(utils, scenarioName) {
    this.utils = utils;
    this.config = utils.getConfig();
    this.scenarioName = scenarioName;
    this.additionalUsersRatio = 1.1;
    this.seedRequestConcurrency = this.parsePositiveInteger(
      this.utils.getEnv('LOAD_TEST_SEED_REQUEST_CONCURRENCY'),
      5
    );
    this.seedRequestRetries = this.parseNonNegativeInteger(
      this.utils.getEnv('LOAD_TEST_SEED_REQUEST_RETRIES'),
      3
    );
    this.seedRetryDelaySeconds = this.parsePositiveNumber(
      this.utils.getEnv('LOAD_TEST_SEED_RETRY_DELAY_SECONDS'),
      2
    );
    this.seedRequestTimeout = this.utils.getEnv('LOAD_TEST_SEED_REQUEST_TIMEOUT') ?? '120s';
    this.smokeConfig = this.config.endpoints[scenarioName].smoke;
    this.averageConfig = this.config.endpoints[scenarioName].average;
    this.stressConfig = this.config.endpoints[scenarioName].stress;
    this.spikeConfig = this.config.endpoints[scenarioName].spike;
    this.profileDefinitions = [
      {
        name: 'smoke',
        key: 'run_smoke',
        countRequests: () => this.countSmokeRequest(),
      },
      {
        name: 'average',
        key: 'run_average',
        countRequests: () => this.countAverageRequest(),
      },
      {
        name: 'stress',
        key: 'run_stress',
        countRequests: () => this.countStressRequest(),
      },
      {
        name: 'spike',
        key: 'run_spike',
        countRequests: () => this.countSpikeRequest(),
      },
    ];
  }

  *usersGenerator(numberOfUsers) {
    for (let i = 0; i < numberOfUsers; i++) {
      const user = this.utils.generateUser();

      yield user;
    }
  }

  prepareUserBatch(batchSize) {
    const generator = this.usersGenerator(batchSize);
    const batch = [];
    const userPasswords = {};

    for (let requestIndex = 0; requestIndex < batchSize; requestIndex++) {
      const user = generator.next().value;
      batch.push(user);
      userPasswords[user.email] = user.password;
    }

    return [batch, userPasswords];
  }

  prepareRequest(userCount, serviceToken) {
    const [batch, userPasswords] = this.prepareUserBatch(userCount);

    const payload = JSON.stringify({
      users: batch,
    });

    return {
      request: {
        method: 'POST',
        url: `${this.utils.getBaseUsersUrl()}/batch`,
        body: payload,
        params: {
          ...this.utils.getJsonHeaderWithAuth(serviceToken),
          timeout: this.seedRequestTimeout,
        },
      },
      passwords: userPasswords,
      userCount,
    };
  }

  *requestGenerator(numberOfUsers, batchSize, serviceToken) {
    let remainingUsers = numberOfUsers;

    while (remainingUsers > 0) {
      const userCount = Math.min(batchSize, remainingUsers);
      remainingUsers -= userCount;

      yield this.prepareRequest(userCount, serviceToken);
    }
  }

  prepareRequestBatch(numberOfUsers, batchSize, serviceToken) {
    const generator = this.requestGenerator(numberOfUsers, batchSize, serviceToken);
    const requestBatch = [];
    let nextRequest = generator.next();

    while (!nextRequest.done) {
      requestBatch.push(nextRequest.value);
      nextRequest = generator.next();
    }

    return requestBatch;
  }

  insertUsers(numberOfUsers) {
    const serviceToken = this.utils.getCLIVariable('serviceToken');
    if (serviceToken === 'undefined' || serviceToken === '') {
      throw new Error('Missing serviceToken environment variable for batch user creation');
    }

    const configuredBatchSize = this.config.endpoints.createUserBatch?.batchSize ?? 10;
    const safeBatchSize = configuredBatchSize > 0 ? configuredBatchSize : 10;
    const batchSize = Math.min(safeBatchSize, numberOfUsers);
    const pendingRequests = this.prepareRequestBatch(numberOfUsers, batchSize, serviceToken);
    const users = [];

    for (let index = 0; index < pendingRequests.length; index += this.seedRequestConcurrency) {
      const chunk = pendingRequests.slice(index, index + this.seedRequestConcurrency);
      users.push(...this.insertRequestChunk(chunk, serviceToken));
    }

    return users;
  }

  insertRequestChunk(requests, serviceToken) {
    let pendingRequests = requests;
    const users = [];

    for (let attempt = 0; attempt <= this.seedRequestRetries; attempt++) {
      const failedRequests = [];
      const responses = http.batch(pendingRequests.map(({ request }) => request));

      responses.forEach((response, index) => {
        const batchRequest = pendingRequests[index];

        if (response.status === 200 || response.status === 201) {
          users.push(...this.parseCreatedUsers(response, batchRequest.passwords));

          return;
        }

        if (this.isRetryableResponse(response) && attempt < this.seedRequestRetries) {
          failedRequests.push(this.prepareRequest(batchRequest.userCount, serviceToken));

          return;
        }

        throw new Error(`Batch request failed with status ${response.status}: ${response.body}`);
      });

      if (failedRequests.length === 0) {
        return users;
      }

      pendingRequests = failedRequests;
      sleep(this.seedRetryDelaySeconds * (attempt + 1));
    }

    return users;
  }

  parseCreatedUsers(response, passwords) {
    try {
      return JSON.parse(response.body).map(user => {
        user.password = passwords[user.email];

        return user;
      });
    } catch (parseError) {
      throw new Error(`Failed to parse batch response: ${response.body}`, { cause: parseError });
    }
  }

  isRetryableResponse(response) {
    return (
      response.status === 0 ||
      response.status === 408 ||
      response.status === 429 ||
      response.status >= 500
    );
  }

  parsePositiveInteger(value, defaultValue) {
    const parsed = Number.parseInt(value, 10);

    return Number.isFinite(parsed) && parsed > 0 ? parsed : defaultValue;
  }

  parseNonNegativeInteger(value, defaultValue) {
    const parsed = Number.parseInt(value, 10);

    return Number.isFinite(parsed) && parsed >= 0 ? parsed : defaultValue;
  }

  parsePositiveNumber(value, defaultValue) {
    const parsed = Number.parseFloat(value);

    return Number.isFinite(parsed) && parsed > 0 ? parsed : defaultValue;
  }

  countRequestForRampingRate(startRps, targetRps, duration) {
    const acceleration = (targetRps - startRps) / duration;

    return Math.round(startRps * duration + (acceleration * duration * duration) / 2);
  }

  /**
   * Creates the users that the scenario needs, in the setup stage, and returns them.
   *
   * @param {{withTokens?: boolean, freshEmails?: boolean, confirmed?: boolean}} options `withTokens` signs every
   *   user in and keeps the tokens; `freshEmails` empties the mailbox first and waits until every confirmation mail
   *   arrived and the mailbox is quiet; `confirmed` also confirms every account with the token of its mail, for the
   *   scenarios (two-factor setup, passkey registration) that refuse an unconfirmed account.
   */
  prepareUsers({ withTokens = false, freshEmails = false, confirmed = false } = {}) {
    const mails = new MailCatcherUtils(this.utils);
    const readMails = freshEmails || confirmed;
    if (readMails) {
      mails.clearMessages();
    }
    const users = this.insertUsers(this.countTotalRequest());
    if (readMails) {
      mails.awaitMails(users.length, 'confirmation emails');
    }
    if (confirmed) {
      this.confirmUsers(mails.getConfirmationTokens(users.length));
      mails.clearMessages();
    }
    if (withTokens) {
      this.signInUsers(users);
    }

    return users;
  }

  confirmUsers(tokens) {
    for (let index = 0; index < tokens.length; index += this.seedRequestConcurrency) {
      const responses = http.batch(
        tokens.slice(index, index + this.seedRequestConcurrency).map(token => ({
          method: 'PATCH',
          url: `${this.utils.getBaseUsersUrl()}/confirm`,
          body: JSON.stringify({ token }),
          params: { ...this.utils.getMergePatchHeader(), timeout: this.seedRequestTimeout },
        }))
      );
      responses.forEach(response => {
        if (response.status !== 200) {
          throw new Error(
            `Confirming a seeded user failed with status ${response.status}: ${response.body}`
          );
        }
      });
    }
  }

  signInUsers(users) {
    for (let index = 0; index < users.length; index += this.seedRequestConcurrency) {
      const chunk = users.slice(index, index + this.seedRequestConcurrency);
      const responses = http.batch(
        chunk.map(user => ({
          method: 'POST',
          url: `${this.utils.getBaseUrl()}/signin`,
          body: JSON.stringify({ email: user.email, password: user.password, rememberMe: false }),
          params: { ...this.utils.getJsonHeader(), timeout: this.seedRequestTimeout },
        }))
      );
      responses.forEach((response, offset) => {
        const body = response.status === 200 ? JSON.parse(response.body) : {};
        chunk[offset].accessToken = body.access_token;
        chunk[offset].refreshToken = body.refresh_token;
      });
    }
  }

  countTotalRequest() {
    const totalRequests = this.getProfileDefinitions()
      .filter(profile => this.utils.getCLIVariable(profile.key) !== 'false')
      .reduce((requests, profile) => requests + profile.countRequests(), 0);

    return Math.round(totalRequests * this.additionalUsersRatio);
  }

  countPreparedUsersBeforeProfile(profileName) {
    const totalRequests = this.countRequestsBeforeProfile(profileName);

    return Math.round(totalRequests * this.additionalUsersRatio);
  }

  countRequestsBeforeProfile(profileName) {
    let requests = 0;

    for (const profile of this.getProfileDefinitions()) {
      if (profile.name === profileName) {
        return requests;
      }

      if (this.utils.getCLIVariable(profile.key) !== 'false') {
        requests += profile.countRequests();
      }
    }

    throw new Error(`Unknown load test profile "${profileName}"`);
  }

  getMessageNumberForProfile(profileName, iterationInTest) {
    return this.countPreparedUsersBeforeProfile(profileName) + iterationInTest + 1;
  }

  /**
   * Keeps only the id and the access token of every user, as two parallel arrays of strings.
   *
   * k6 hands the return value of setup() to every VU as JSON, and every VU decodes it before its first iteration.
   * Fourteen thousand user objects with five fields each cost every VU a second of CPU, which, summed over 300 VUs at
   * the start of a profile, starves the host and queues requests. Two arrays of strings decode in a fraction of that.
   * One big string per field is not an alternative: k6 scans the whole string each time an iteration reads it.
   */
  compactUsers(users) {
    return {
      count: users.length,
      ids: users.map(user => `${user.id}`),
      accessTokens: users.map(user => user.accessToken ?? ''),
    };
  }

  /** Creates the users, signs them in and returns them in the compact form of `compactUsers`. */
  prepareCompactUsers() {
    return this.compactUsers(this.prepareUsers({ withTokens: true }));
  }

  readCompactUser(compact, userIndex) {
    const position = userIndex % compact.count;
    const accessToken = compact.accessTokens[position];

    return { id: compact.ids[position], accessToken: accessToken === '' ? undefined : accessToken };
  }

  pickCompactUser(compact, userIndex) {
    if (compact.count === 0) {
      throw new Error(`No inserted users are available for "${this.scenarioName}"`);
    }

    const user = this.readCompactUser(compact, userIndex);
    this.utils.checkUserIsDefined(user);

    return user;
  }

  pickRandomCompactUser(compact) {
    return this.pickCompactUser(compact, this.utils.getRandomNumber(0, compact.count - 1));
  }

  pickCompactUserForProfile(compact, profileName, iterationInTest) {
    return this.pickCompactUser(
      compact,
      this.getMessageNumberForProfile(profileName, iterationInTest) - 1
    );
  }

  pickUser(users, userIndex) {
    if (users.length === 0) {
      throw new Error(`No inserted users are available for "${this.scenarioName}"`);
    }

    const user = users[userIndex % users.length];
    this.utils.checkUserIsDefined(user);

    return user;
  }

  pickUserForProfile(users, profileName, iterationInTest) {
    return this.pickUser(users, this.getMessageNumberForProfile(profileName, iterationInTest) - 1);
  }

  wrapMessageNumberForUsers(users, messageNumber) {
    if (users.length === 0) {
      throw new Error(`No inserted users are available for "${this.scenarioName}"`);
    }

    return ((messageNumber - 1) % users.length) + 1;
  }

  getProfileDefinitions() {
    return this.profileDefinitions;
  }

  countSmokeRequest() {
    return this.smokeConfig.rps * this.smokeConfig.duration;
  }

  countAverageRequest() {
    return this.countDefaultRequests(this.averageConfig);
  }

  countStressRequest() {
    return this.countDefaultRequests(this.stressConfig);
  }

  countDefaultRequests(config) {
    const riseRequests = this.countRequestForRampingRate(0, config.rps, config.duration.rise);

    const plateauRequests = config.rps * config.duration.plateau;

    const fallRequests = this.countRequestForRampingRate(config.rps, 0, config.duration.fall);

    return riseRequests + plateauRequests + fallRequests;
  }

  countSpikeRequest() {
    const spikeRiseRequests = this.countRequestForRampingRate(
      0,
      this.spikeConfig.rps,
      this.spikeConfig.duration.rise
    );

    const spikeFallRequests = this.countRequestForRampingRate(
      this.spikeConfig.rps,
      0,
      this.spikeConfig.duration.fall
    );

    return spikeRiseRequests + spikeFallRequests;
  }
}
