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
   * How long the relay may need for `count` mails: the relay sends one mail at a time, about 35 mails a second at
   * the least, and the floor covers a small count and a slow start.
   */
  secondsToDeliver(count) {
    return Math.max(60, Math.ceil(count / 20) + 30);
  }

  /**
   * Waits for `expectedCount` mails, then for a quiet mailbox, and throws when fewer arrived: a scenario that
   * starts with mails missing reads a token that is not there and reports a 400 that is not the service's.
   */
  awaitMails(expectedCount, description = 'mails') {
    const maxWaitSeconds = this.secondsToDeliver(expectedCount);
    const arrived = this.waitForEmails(expectedCount, maxWaitSeconds);
    this.waitForQuietMailbox(3, maxWaitSeconds);
    const count = this.getMessageCount();
    const recipients = this.getDistinctMessages().length;
    if (!arrived || recipients < expectedCount) {
      throw new Error(
        `Only ${recipients} of ${expectedCount} ${description} arrived (${count} mails in the mailbox)`
      );
    }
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
   * Every message that Mailpit holds, oldest first.
   */
  getAllMessages() {
    const messages = [];
    // The next page starts after the messages read so far, so the offset is their count, not a running sum of it.
    for (;;) {
      const response = http.get(`${this.mailUrl}/messages?start=${messages.length}&limit=500`);
      const page = response.status === 200 ? JSON.parse(response.body) : { messages: [], total: 0 };
      if (page.messages.length === 0) {
        break;
      }
      messages.push(...page.messages);
      if (messages.length >= page.total) {
        break;
      }
    }
    // The identifier breaks a tie of the creation time, so that every virtual user numbers the mails alike.
    messages.sort((a, b) => {
      if (a.Created !== b.Created) {
        return a.Created < b.Created ? -1 : 1;
      }
      return a.ID < b.ID ? -1 : a.ID > b.ID ? 1 : 0;
    });

    return messages;
  }

  /**
   * The first mail of every recipient, oldest first. A scenario that confirms a password reset makes the service
   * send a second mail ("Password Reset Confirmed") to the same recipient while other virtual users still read their
   * list: a list that holds those mails numbers the reset mails differently, and two users then take one token. The
   * first mail of a recipient is the one that the setup waited for.
   */
  getDistinctMessages() {
    const seen = new Set();

    return this.getAllMessages().filter(message => {
      const recipient = (message.To?.[0]?.Address ?? message.ID).toLowerCase();
      if (seen.has(recipient)) {
        return false;
      }
      seen.add(recipient);

      return true;
    });
  }

  /**
   * The identifiers of the first mail of every recipient, oldest first, read once per virtual user and kept: the
   * scenarios wait for all their mails before they read one.
   */
  getMessageIds() {
    if (this.messageIds.length === 0) {
      this.messageIds = this.getDistinctMessages().map(message => message.ID);
    }

    return this.messageIds;
  }

  /**
   * The confirmation tokens of messages 1..`count`, read once in the setup stage.
   *
   * Reading them in the iterations made every virtual user list the whole mailbox on its first iteration (16 pages of 500
   * mails for 7,800 mails) and fetch one mail per iteration: with 150 to 200 virtual users Mailpit answered slowly or not
   * at all, a list that failed stayed empty and was read again by the next iteration, and the requests of the scenario
   * (which carry the tag of the profile) took the time of Mailpit. Here the mailbox is listed once and the iterations
   * only send the request under test.
   */
  getConfirmationTokens(count, concurrency = 20) {
    const ids = this.getMessageIds().slice(0, count);
    const tokens = [];
    for (let index = 0; index < ids.length; index += concurrency) {
      const responses = http.batch(
        ids
          .slice(index, index + concurrency)
          .map(id => ['GET', `${this.mailUrl}/message/${id}/raw`, null, { timeout: '60s' }])
      );
      responses.forEach(response => {
        tokens.push(response.status === 200 ? this.extractConfirmationToken(response.body) : null);
      });
    }
    const missing = tokens.filter(token => token === null).length;
    if (tokens.length < count || missing > 0) {
      throw new Error(
        `Only ${tokens.length - missing} of ${count} confirmation tokens could be read from the mails`
      );
    }

    return tokens;
  }

  /**
   * The confirmation token of every address in `emails`, from the first mail to that address. Only these recipients
   * are read, so a mail that an earlier scenario still delivers after the mailbox was emptied (a password reset, say)
   * is never taken for a confirmation. Waits until every address has a mail.
   */
  getConfirmationTokensFor(emails, concurrency = 20) {
    const wanted = new Set(emails.map(email => email.toLowerCase()));
    const maxWaitSeconds = this.secondsToDeliver(wanted.size);
    // The setup runs once per scenario. The count is one cheap request: the whole mailbox is listed again only when
    // it holds enough mails and its count changed, or 2 s after the last listing (a listing that came back short
    // is retried), all within one time budget.
    let firstMails = new Map();
    let listedAt = -1;
    let lastListing = -Infinity;
    for (let waited = 0; waited <= maxWaitSeconds; waited += 0.5) {
      const count = this.getMessageCount();
      if (count >= wanted.size && (count !== listedAt || waited - lastListing >= 2)) {
        listedAt = count;
        lastListing = waited;
        firstMails = new Map();
        this.getAllMessages().forEach(message => {
          const recipient = (message.To?.[0]?.Address ?? '').toLowerCase();
          if (wanted.has(recipient) && !firstMails.has(recipient)) {
            firstMails.set(recipient, message.ID);
          }
        });
        if (firstMails.size === wanted.size) {
          break;
        }
      }
      sleep(0.5);
    }
    const ids = [...firstMails.values()];
    const tokens = [];
    for (let index = 0; index < ids.length; index += concurrency) {
      const responses = http.batch(
        ids
          .slice(index, index + concurrency)
          .map(id => ['GET', `${this.mailUrl}/message/${id}/raw`, null, { timeout: '60s' }])
      );
      responses.forEach(response => {
        const token = response.status === 200 ? this.extractConfirmationToken(response.body) : null;
        if (token !== null) {
          tokens.push(token);
        }
      });
    }
    if (tokens.length < wanted.size) {
      throw new Error(
        `Only ${tokens.length} of ${wanted.size} confirmation tokens could be read from the mails`
      );
    }

    return tokens;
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
