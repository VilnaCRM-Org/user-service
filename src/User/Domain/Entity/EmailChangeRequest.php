<?php

declare(strict_types=1);

namespace App\User\Domain\Entity;

use DateTimeImmutable;

/**
 * A pending e-mail change. The account keeps its current address until the
 * confirmation token (mailed to the NEW address) is presented; the
 * cancellation token (mailed to the OLD address) withdraws the request.
 * Both tokens are stored as SHA-256 hashes.
 */
final class EmailChangeRequest
{
    public function __construct(
        private string $confirmationTokenHash,
        private string $cancellationTokenHash,
        private string $userID,
        private string $oldEmail,
        private string $newEmail,
        private DateTimeImmutable $expiresAt,
        private DateTimeImmutable $createdAt
    ) {
    }

    public function getConfirmationTokenHash(): string
    {
        return $this->confirmationTokenHash;
    }

    public function getCancellationTokenHash(): string
    {
        return $this->cancellationTokenHash;
    }

    public function getUserID(): string
    {
        return $this->userID;
    }

    public function getOldEmail(): string
    {
        return $this->oldEmail;
    }

    public function getNewEmail(): string
    {
        return $this->newEmail;
    }

    public function getExpiresAt(): DateTimeImmutable
    {
        return $this->expiresAt;
    }

    public function getCreatedAt(): DateTimeImmutable
    {
        return $this->createdAt;
    }

    public function isExpired(DateTimeImmutable $now): bool
    {
        return $this->expiresAt < $now;
    }
}
