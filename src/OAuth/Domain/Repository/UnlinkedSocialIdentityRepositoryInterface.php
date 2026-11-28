<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Repository;

use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\ValueObject\OAuthProvider;

interface UnlinkedSocialIdentityRepositoryInterface
{
    public function save(UnlinkedSocialIdentity $unlinkedSocialIdentity): void;

    public function findByUserAndProviderAccount(
        string $userId,
        OAuthProvider $provider,
        string $providerId,
    ): ?UnlinkedSocialIdentity;

    public function delete(UnlinkedSocialIdentity $unlinkedSocialIdentity): void;
}
