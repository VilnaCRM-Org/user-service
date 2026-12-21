import http from 'k6/http';
import InsertUsersUtils from '../utils/insertUsersUtils.js';
import ScenarioUtils from '../utils/scenarioUtils.js';
import Utils from '../utils/utils.js';
import MailCatcherUtils from '../utils/mailCatcherUtils.js';

const scenarioName = 'getUsers';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const usersToGetInOneRequest = utils.getConfig().endpoints[scenarioName].usersToGetInOneRequest;
const mailCatcherUtils = new MailCatcherUtils(utils);

export const options = scenarioUtils.getOptions();

export function setup() {
  return { users: insertUsersUtils.prepareCompactUsers() };
}

export default function getUsers(data) {
  const user = insertUsersUtils.pickRandomCompactUser(data.users);

  const page = utils.getRandomNumber(1, 5);

  const response = http.get(
    `${utils.getBaseUsersUrl()}?page=${page}&itemsPerPage=${usersToGetInOneRequest}&partial=true`,
    utils.getJsonHeaderWithAuth(user.accessToken)
  );

  utils.checkResponse(response, 'is status 200', res => res.status === 200);
}

export function teardown() {
  mailCatcherUtils.clearMessages();
}
