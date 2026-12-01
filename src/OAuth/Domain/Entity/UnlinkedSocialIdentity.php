<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Entity;

use App\OAuth\Domain\ValueObject\OAuthProvider;
use DateTimeImmutable;

/**
 * Remembers that a user explicitly unlinked one provider account, so that the
 * next sign-in with it does not silently re-attach it to the same user.
 */
final class UnlinkedSocialIdentity
{
    public function __construct(
        private string $id,
        private OAuthProvider $provider,
        private string $providerId,
        private string $userId,
        private DateTimeImmutable $unlinkedAt,
    ) {
    }

    public function getId(): string
    {
        return $this->id;
    }

    public function getProvider(): OAuthProvider
    {
        return $this->provider;
    }

    public function getProviderId(): string
    {
        return $this->providerId;
    }

    public function getUserId(): string
    {
        return $this->userId;
    }

    public function getUnlinkedAt(): DateTimeImmutable
    {
        return $this->unlinkedAt;
    }
}
