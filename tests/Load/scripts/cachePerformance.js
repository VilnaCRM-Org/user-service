import exec from 'k6/execution';
import http from 'k6/http';
import { check } from 'k6';
import { Trend, Rate, Counter } from 'k6/metrics';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';

const scenarioName = 'cachePerformance';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);

// Custom metrics for cache performance analysis
const requestDuration = new Trend('cache_request_duration', true);
const successRate = new Rate('cache_success_rate');
const totalRequests = new Counter('cache_total_requests');
const fastResponses = new Counter('cache_fast_responses'); // < 100ms suggests cache hit

// Threshold for "fast" response (likely cache hit)
// Note: This is heuristic-based. Real cache verification is done in integration tests.
const FAST_RESPONSE_THRESHOLD_MS = 100;

export function setup() {
  // Warm up phase: access each user once to populate cache
  const users = insertUsersUtils.prepareUsers({ withTokens: true });

  const warmupCount = Math.min(users.length, 100);
  let warmupSuccesses = 0;

  for (let index = 0; index < warmupCount; index += 1) {
    const user = users[index];

    const response = http.get(
      `${utils.getBaseUsersUrl()}/${user.id}`,
      utils.getJsonHeaderWithAuth(user.accessToken)
    );

    if (response.status === 200 && response.body && response.body.length > 0) {
      warmupSuccesses++;
    }
  }

  if (warmupSuccesses === 0) {
    throw new Error('Cache warmup failed - no successful responses. Check if API is running.');
  }

  // Only the warmed-up users are read by the iterations; every VU parses what setup returns, so return just those.
  return {
    users: users.slice(0, warmupCount).map(({ id, accessToken }) => ({ id, accessToken })),
    warmupCount,
  };
}

export const options = scenarioUtils.getOptions();
// A cache that fails requests is a failure, whatever its speed.
options.thresholds.http_req_failed = ['rate<0.01'];

export default function cachePerformance(data) {
  const userIndex = exec.scenario.iterationInTest % data.warmupCount;
  const user = data.users[userIndex];
  utils.checkUserIsDefined(user);

  const { id } = user;

  const response = http.get(
    `${utils.getBaseUsersUrl()}/${id}`,
    utils.getJsonHeaderWithAuth(user.accessToken)
  );

  // Record metrics
  totalRequests.add(1);
  requestDuration.add(response.timings.duration);

  const isSuccess = check(response, {
    'status is 200': r => r.status === 200,
    'response has data': r => r.body && r.body.length > 0,
  });

  successRate.add(isSuccess ? 1 : 0);

  // Track fast responses (likely cache hits)
  if (isSuccess && response.timings.duration < FAST_RESPONSE_THRESHOLD_MS) {
    fastResponses.add(1);
  }
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
