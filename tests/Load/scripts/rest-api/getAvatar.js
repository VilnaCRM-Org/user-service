import http from 'k6/http';
import encoding from 'k6/encoding';
import ScenarioUtils from '../../utils/scenarioUtils.js';
import Utils from '../../utils/utils.js';
import InsertUsersUtils from '../../utils/insertUsersUtils.js';
import MailCatcherUtils from '../../utils/mailCatcherUtils.js';

const scenarioName = 'getAvatar';

const utils = new Utils();
const scenarioUtils = new ScenarioUtils(utils, scenarioName);
const insertUsersUtils = new InsertUsersUtils(utils, scenarioName);
const mailCatcherUtils = new MailCatcherUtils(utils);

const users = insertUsersUtils.loadInsertedUsers();

// 64x64 PNG; the server re-encodes it to a 512x512 WebP stored under a generated key.
const avatarPng = encoding.b64decode(
  'iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAACXBIWXMAAA7EAAAOxAGVKw4bAAAAUUlEQVRo3u3PQQkAMAzAwAwqfNKnYo/ChRi4U3dq89PqAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAP73ACKFA3bEofV1AAAAAElFTkSuQmCC'
);

export const options = scenarioUtils.getOptions();

// The route is public and served by the local storage driver, so a single photo is uploaded
// once and then requested by every iteration.
export function setup() {
  const owner = users[0];
  utils.checkUserIsDefined(owner);

  const response = http.post(
    `${utils.getBaseHttpUrl()}/${owner.id}/avatar`,
    { avatar: http.file(avatarPng, 'avatar.png', 'image/png') },
    { headers: { Authorization: `Bearer ${owner.accessToken}` } }
  );
  utils.checkResponse(response, 'avatar uploaded', res => res.status === 200);

  const avatarUrl = response.json('avatarUrl');

  return { key: avatarUrl.substring(avatarUrl.lastIndexOf('/') + 1) };
}

export default function getAvatar(data) {
  const response = http.get(`${utils.getBaseUrl()}/avatars/${data.key}`);

  utils.checkResponse(response, 'is status 200', res => res.status === 200);
  utils.checkResponse(response, 'is image/webp', res =>
    String(res.headers['Content-Type']).startsWith('image/webp')
  );
}

export function teardown(data) {
  mailCatcherUtils.clearMessages();
}
