import encoding from 'k6/encoding';
import exec from 'k6/execution';
import http from 'k6/http';

import SoakUtils from '../utils/soakUtils.js';
import Utils from '../utils/utils.js';

const utils = new Utils();
const soakUtils = new SoakUtils(utils);

// 64x64 PNG; the server re-encodes it to a WebP and stores it under a generated key.
const avatarPng = encoding.b64decode(
  'iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAACXBIWXMAAA7EAAAOxAGVKw4bAAAAUUlEQVRo3u3PQQkAMAzAwAwqfNKnYo/ChRi4U3dq89PqAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAP73ACKFA3bEofV1AAAAAElFTkSuQmCC'
);

export const options = soakUtils.getOptions();

export function setup() {
  return { users: soakUtils.seedUsers(20) };
}

// Upload, then delete: the flow that holds an image and a stored object for a moment.
export default function avatarCycle(data) {
  const user = data.users[exec.scenario.iterationInTest % data.users.length];
  const upload = http.post(
    `${utils.getBaseUsersUrl()}/${user.id}/avatar`,
    { avatar: http.file(avatarPng, 'avatar.png', 'image/png') },
    { headers: { Authorization: `Bearer ${user.accessToken}` } }
  );
  utils.checkResponse(upload, 'avatar upload is status 200', res => res.status === 200);

  const removal = http.del(`${utils.getBaseUsersUrl()}/${user.id}/avatar`, null, {
    headers: { Authorization: `Bearer ${user.accessToken}` },
  });
  utils.checkResponse(removal, 'avatar removal is status 204', res => res.status === 204);
}
