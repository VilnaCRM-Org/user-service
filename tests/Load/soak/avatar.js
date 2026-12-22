import { check } from 'k6';
import encoding from 'k6/encoding';
import http from 'k6/http';

import SoakFlowUtils from '../utils/soakFlowUtils.js';
import SoakUtils from '../utils/soakUtils.js';
import Utils from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);
const flows = new SoakFlowUtils(utils);

// 64x64 PNG; the server re-encodes it to a WebP and stores it under a generated key.
const avatarPng = encoding.b64decode(
  'iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAACXBIWXMAAA7EAAAOxAGVKw4bAAAAUUlEQVRo3u3PQQkAMAzAwAwqfNKnYo/ChRi4U3dq89PqAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAP73ACKFA3bEofV1AAAAAElFTkSuQmCC'
);

export const options = soakUtils.getOptions();

export function setup() {
  return { users: soakUtils.seedUsers(20) };
}

// Upload, serve, delete: the flow that holds an image and a stored object for a moment. The stack serves avatars from the
// local storage driver.
export default function avatarCycle(data) {
  const user = flows.ownUser(data.users);
  const auth = { Authorization: `Bearer ${user.accessToken}` };
  const upload = http.post(
    `${utils.getBaseUsersUrl()}/${user.id}/avatar`,
    { avatar: http.file(avatarPng, 'avatar.png', 'image/png') },
    { headers: auth }
  );
  if (!check(upload, { 'avatar upload is status 200': res => res.status === 200 })) {
    return;
  }

  // The answer names the public address; the key is read from it, so that the request goes to the service under test.
  const avatarUrl = String(upload.json('avatarUrl'));
  const servedUrl = `${utils.getBaseUrl()}/avatars/${avatarUrl.substring(avatarUrl.lastIndexOf('/') + 1)}`;
  const served = http.get(servedUrl, { responseType: 'none' });
  check(served, {
    'avatar is served with status 200': res => res.status === 200,
    'avatar is served as image/webp': res =>
      String(res.headers['Content-Type']).startsWith('image/webp'),
  });

  const removal = http.del(`${utils.getBaseUsersUrl()}/${user.id}/avatar`, null, { headers: auth });
  check(removal, { 'avatar removal is status 204': res => res.status === 204 });

  const gone = http.get(servedUrl, {
    responseCallback: http.expectedStatuses(404),
  });
  check(gone, { 'a removed avatar is status 404': res => res.status === 404 });
}
