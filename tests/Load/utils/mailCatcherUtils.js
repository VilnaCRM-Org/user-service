import http from 'k6/http';
import { sleep } from 'k6';

/**
 * Reads the mails of the Mailpit that receives what the mail relay sends.
 *
 * A message is addressed by its number: the position, from 1, of the message among those that Mailpit holds,
 * ordered by arrival.
 */
export default class MailCatcherUtils {
  constructor(utils) {
    this.utils = utils;
    this.config = utils.getConfig();
    const host = this.utils.getEnv('API_HOST') ?? this.config.apiHost;
    const port = this.utils.getEnv('MAILPIT_PORT') ?? this.config.mailpitPort;
    this.mailUrl = `http://${host}:${port}/api/v1`;
    this.messageIds = [];
  }

  clearMessages() {
    this.messageIds = [];
    http.del(`${this.mailUrl}/messages`);
  }

  getMessageCount() {
    const response = http.get(`${this.mailUrl}/messages?limit=1`);
    if (response.status === 200 && response.body) {
      try {
        return JSON.parse(response.body).total;
      } catch {
        return 0;
      }
    }
    return 0;
  }

  waitForEmails(expectedCount, maxWaitSeconds = 30) {
    const pollInterval = 0.5;
    const maxAttempts = maxWaitSeconds / pollInterval;

    for (let attempt = 0; attempt < maxAttempts; attempt++) {
      const count = this.getMessageCount();
      if (count >= expectedCount) {
        return true;
      }
      sleep(pollInterval);
    }
    return false;
  }

  /**
   * Waits until no mail has arrived for `quietSeconds`, so that the mails of an earlier step cannot be taken for
   * those of the next one.
   */
  waitForQuietMailbox(quietSeconds = 3, maxWaitSeconds = 60) {
    let previous = -1;
    let quietSince = 0;

    for (let waited = 0; waited < maxWaitSeconds; waited += 0.5) {
      const count = this.getMessageCount();
      quietSince = count === previous ? quietSince + 0.5 : 0;
      if (quietSince >= quietSeconds) {
        return true;
      }
      previous = count;
      sleep(0.5);
    }
    return false;
  }

  /**
   * The identifiers of every message, oldest first, read once per virtual user and kept: the scenarios wait for
   * all their mails before they read one.
   */
  getMessageIds() {
    if (this.messageIds.length > 0) {
      return this.messageIds;
    }
    const messages = [];
    for (let start = 0; ; start += messages.length) {
      const response = http.get(`${this.mailUrl}/messages?start=${start}&limit=500`);
      const page = response.status === 200 ? JSON.parse(response.body) : { messages: [], total: 0 };
      if (page.messages.length === 0) {
        break;
      }
      messages.push(...page.messages);
      if (messages.length >= page.total) {
        break;
      }
    }
    messages.sort((a, b) => (a.Created < b.Created ? -1 : a.Created > b.Created ? 1 : 0));
    this.messageIds = messages.map(message => message.ID);
    return this.messageIds;
  }

  getRawMessage(messageNumber) {
    const id = this.getMessageIds()[messageNumber - 1];
    if (id === undefined) {
      return '';
    }

    return http.get(`${this.mailUrl}/message/${id}/raw`).body;
  }

  getConfirmationToken(messageNumber) {
    return this.extractConfirmationToken(this.getRawMessage(messageNumber));
  }

  extractConfirmationToken(emailBody) {
    const decodedBody = this.decodeQuotedPrintable(emailBody);
    const linkRegex = /\/confirm-email\?(?:[^"'\s<>#]*?&(?:amp;)?)?token=([^"'\s<>&#]+)/i;
    const match = decodedBody.match(linkRegex);
    if (match && match[1]) {
      try {
        return decodeURIComponent(match[1]);
      } catch {
        return match[1];
      }
    }
    return null;
  }

  decodeQuotedPrintable(body) {
    return body
      .replace(/=\r?\n/g, '')
      .replace(/=([0-9A-F]{2})/gi, (_, hex) => String.fromCharCode(parseInt(hex, 16)));
  }

  getPasswordResetToken(messageNumber) {
    return this.extractPasswordResetToken(this.getRawMessage(messageNumber));
  }

  extractPasswordResetToken(emailBody) {
    const tokenRegex = /Token:\s*([a-f0-9]+(?:=\r?\n\s*[a-f0-9]+)*)/i;
    const hexPattern = /[a-f0-9]/gi;
    const match = emailBody.match(tokenRegex);
    if (match && match[1]) {
      const matches = match[1].match(hexPattern);
      return matches.join('');
    }
    return null;
  }
}
