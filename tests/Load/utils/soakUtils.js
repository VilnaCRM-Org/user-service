import http from 'k6/http';

import MailCatcherUtils from './mailCatcherUtils.js';

/**
 * Helpers of the soak scenarios: a steady, long arrival rate against one long-running flow.
 *
 * The soak profile is the `soak` object of the load-test config: `rps`, `vus`, `durationSeconds` and `p95` (ms).
 * `SOAK_DURATION` (seconds) and `SOAK_RPS` override the first two for one run; the soak driver
 * (`run-soak.sh`) runs the scenario in rounds and compares the memory of the service between them.
 */
export default class SoakUtils {
  constructor(utils) {
    this.utils = utils;
    this.config = utils.getConfig().soak;
  }

  getOptions() {
    const rate = Number(this.utils.getEnv('SOAK_RPS') ?? this.config.rps);
    const duration = Number(this.utils.getEnv('SOAK_DURATION') ?? this.config.durationSeconds);

    return {
      setupTimeout: '10m',
      teardownTimeout: '1m',
      scenarios: {
        soak: {
          executor: 'constant-arrival-rate',
          rate,
          timeUnit: '1s',
          duration: `${duration}s`,
          preAllocatedVUs: this.config.vus,
          maxVUs: this.config.vus * 2,
        },
      },
      thresholds: {
        checks: ['rate>0.99'],
        http_req_duration: [`p(95)<${this.config.p95}`],
      },
    };
  }

  /**
   * Registers `count` users with the service token and signs each in; returns their ids, credentials and tokens.
   */
  seedUsers(count) {
    const serviceToken = this.utils.getEnv('serviceToken');
    if (serviceToken === undefined) {
      throw new Error(
        'The soak scenarios need the serviceToken environment variable to seed users'
      );
    }
    const users = [];
    for (let created = 0; created < count; created += 10) {
      const batch = [];
      const passwords = {};
      for (let index = created; index < Math.min(count, created + 10); index++) {
        const user = this.utils.generateUser();
        passwords[user.email] = user.password;
        batch.push(user);
      }
      const response = http.post(
        `${this.utils.getBaseUsersUrl()}/batch`,
        JSON.stringify({ users: batch }),
        this.utils.getJsonHeaderWithAuth(serviceToken)
      );
      JSON.parse(response.body).forEach(user =>
        users.push({ ...user, password: passwords[user.email] })
      );
    }
    users.forEach(user => {
      const response = http.post(
        `${this.utils.getBaseUrl()}/signin`,
        JSON.stringify({ email: user.email, password: user.password, rememberMe: false }),
        this.utils.getJsonHeader()
      );
      user.accessToken = JSON.parse(response.body).access_token;
    });

    return users;
  }

  /**
   * Confirms the accounts with the tokens of their confirmation mails: a social link is refused for an unconfirmed one.
   */
  confirmUsers(users) {
    const mailCatcher = new MailCatcherUtils(this.utils);
    mailCatcher.getConfirmationTokensFor(users.map(user => user.email)).forEach(token => {
      const response = http.patch(
        `${this.utils.getBaseUsersUrl()}/confirm`,
        JSON.stringify({ token }),
        this.utils.getMergePatchHeader()
      );
      if (response.status !== 200) {
        throw new Error(`Confirming a seeded user answered ${response.status}`);
      }
    });
  }
}
