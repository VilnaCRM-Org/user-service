<?php

declare(strict_types=1);

namespace App\User\Domain\Entity;

use App\User\Domain\Exception\UserTimedOutException;
use DateTimeImmutable;

final class ConfirmationToken implements ConfirmationTokenInterface
{
    private const SEND_EMAIL_ATTEMPTS_TIME_IN_MINUTES = [
        0 => 1,
        1 => 1,
        2 => 3,
        3 => 4,
        4 => 1440,
    ];

    private int $timesSent;
    private DateTimeImmutable $allowedToSendAfter;

    /**
     * @var array<int, int>
     */
    private array $sendEmailAttemptsTimeInMinutes;

    /**
     * @param string      $tokenValue SHA-256 digest of the plaintext token,
     *                                the only form that is persisted
     * @param string|null $plainToken transient plaintext token, only given
     *                                when a token is issued so the confirmation
     *                                link can be built; never persisted and
     *                                null on a token loaded from storage
     */
    public function __construct(
        private string $tokenValue,
        private string $userID,
        private readonly ?string $plainToken = null
    ) {
        $this->timesSent = 0;
        $this->allowedToSendAfter = new DateTimeImmutable();
        $this->sendEmailAttemptsTimeInMinutes = self::SEND_EMAIL_ATTEMPTS_TIME_IN_MINUTES;
    }

    #[\Override]
    public function getTimesSent(): int
    {
        return $this->timesSent;
    }

    public function setTimesSent(int $timesSent): void
    {
        $this->timesSent = $timesSent;
    }

    #[\Override]
    public function getAllowedToSendAfter(): DateTimeImmutable
    {
        return $this->allowedToSendAfter;
    }

    public function setAllowedToSendAfter(
        DateTimeImmutable $allowedToSendAfter
    ): void {
        $this->allowedToSendAfter = $allowedToSendAfter;
    }

    #[\Override]
    public function getTokenValue(): string
    {
        return $this->tokenValue;
    }

    /**
     * Plaintext token for the confirmation link; null once reconstituted from
     * storage.
     */
    #[\Override]
    public function getPlainToken(): ?string
    {
        return $this->plainToken;
    }

    #[\Override]
    public function getUserID(): string
    {
        return $this->userID;
    }

    public function setTokenValue(string $tokenValue): void
    {
        $this->tokenValue = $tokenValue;
    }

    public function setUserID(string $userID): void
    {
        $this->userID = $userID;
    }

    #[\Override]
    public function send(?DateTimeImmutable $sendAt = null): void
    {
        $datetime = $sendAt ?? new DateTimeImmutable();

        if ($this->allowedToSendAfter >= $datetime) {
            throw new UserTimedOutException($this->allowedToSendAfter);
        }

        $nextAllowedPeriodToSendInMinutes =
            $this->sendEmailAttemptsTimeInMinutes[$this->timesSent] ?? 0;

        $this->allowedToSendAfter =
            $datetime->modify(
                "+ {$nextAllowedPeriodToSendInMinutes} minutes"
            );

        $this->incrementTimesSent();
    }

    private function incrementTimesSent(): void
    {
        ++$this->timesSent;
    }
}
