<?php

declare(strict_types=1);

namespace App\User\Domain\Entity;

interface ConfirmationTokenInterface
{
    public function send(?\DateTimeImmutable $sendAt = null): void;

    /**
     * SHA-256 digest of the token, the only form that is persisted.
     */
    public function getTokenValue(): string;

    /**
     * Plaintext token for the confirmation link; null when the token was
     * reconstituted from storage.
     */
    public function getPlainToken(): ?string;

    public function getUserID(): string;

    public function getTimesSent(): int;

    public function getAllowedToSendAfter(): \DateTimeImmutable;
}
