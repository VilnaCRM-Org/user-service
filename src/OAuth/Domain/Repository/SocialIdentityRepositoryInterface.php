<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Repository;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\ProviderAccountAlreadyLinkedException;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\OAuth\Domain\ValueObject\OAuthProvider;

interface SocialIdentityRepositoryInterface
{
    public function save(SocialIdentity $socialIdentity): void;

    public function findByProviderAndProviderId(
        OAuthProvider $provider,
        string $providerId,
    ): ?SocialIdentity;

    public function findByUserIdAndProvider(
        string $userId,
        OAuthProvider $provider,
    ): ?SocialIdentity;

    /**
     * @return list<SocialIdentity>
     */
    public function findByUserId(string $userId): array;

    /**
     * The removal must be persisted before this returns: the unlink guard
     * counts the identities of the user right afterwards.
     */
    public function delete(SocialIdentity $socialIdentity): void;

    /**
     * Removes the identity and stores the record of the unlink in one flush,
     * so no sign-in can attach the provider account again between the two
     * writes. The record is written before the identity is removed.
     *
     * @throws SocialIdentityNotFoundException when a concurrent unlink won
     */
    public function removeAndRecordUnlink(
        SocialIdentity $socialIdentity,
        UnlinkedSocialIdentity $unlinkRecord,
    ): void;

    /**
     * Stores the identity and deletes the record of an earlier unlink in one
     * flush, so a crash between the two can never leave a stale record behind.
     * It undoes removeAndRecordUnlink and also serves an explicit re-link.
     *
     * @throws ProviderAlreadyLinkedException
     * @throws ProviderAccountAlreadyLinkedException
     */
    public function saveAndForgetUnlink(
        SocialIdentity $socialIdentity,
        UnlinkedSocialIdentity $unlinkRecord,
    ): void;
}
