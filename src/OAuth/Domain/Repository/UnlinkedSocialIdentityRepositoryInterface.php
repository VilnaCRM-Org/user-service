<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Repository;

use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\ValueObject\OAuthProvider;

interface UnlinkedSocialIdentityRepositoryInterface
{
    /**
     * Stores the tombstone. A tombstone that already exists for the same user
     * and provider account is kept and the new record is discarded without
     * error, so the stored `unlinkedAt` is the one of the first unlink.
     */
    public function save(UnlinkedSocialIdentity $unlinkedSocialIdentity): void;

    public function findByUserAndProviderAccount(
        string $userId,
        OAuthProvider $provider,
        string $providerId,
    ): ?UnlinkedSocialIdentity;

    public function delete(UnlinkedSocialIdentity $unlinkedSocialIdentity): void;
}
