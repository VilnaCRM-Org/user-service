<?php

declare(strict_types=1);

namespace App\OAuth\Application\Service;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\LinkSessionEndedException;
use App\OAuth\Domain\Exception\ProviderAccountAlreadyLinkedException;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\OAuth\Domain\Exception\SocialIdentityUnlinkedException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;

final readonly class SocialIdentityLinker
{
    public function __construct(
        private SocialIdentityRepositoryInterface $socialIdentityRepository,
        private IdFactoryInterface $idFactory,
        private UnlinkedSocialIdentityRepositoryInterface $unlinkedRepository,
        private UserRepositoryInterface $userRepository,
    ) {
    }

    public function touch(SocialIdentity $identity): void
    {
        $identity->touchLastUsed(new DateTimeImmutable());
        $this->socialIdentityRepository->save($identity);
    }

    /**
     * Links a provider account found by sign-in (e-mail match or new user).
     *
     * A provider account the user explicitly unlinked must not come back by
     * itself at the next sign-in. Only the signed-in user can link it again.
     *
     * @throws SocialIdentityUnlinkedException
     */
    public function link(
        OAuthProvider $provider,
        string $providerId,
        string $userId,
    ): void {
        if ($this->findUnlinked($userId, $provider, $providerId) !== null) {
            throw new SocialIdentityUnlinkedException();
        }

        $this->store($provider, $providerId, $userId);
    }

    /**
     * Links a provider account the signed-in user explicitly asked for.
     *
     * The record of an earlier unlink is deleted only after the identity was
     * saved, so a link that loses a duplicate race keeps it.
     *
     * @throws LinkSessionEndedException the user of the link flow no longer exists
     * @throws ProviderAccountAlreadyLinkedException
     * @throws ProviderAlreadyLinkedException
     */
    public function linkToUser(
        string $userId,
        OAuthProvider $provider,
        string $providerId,
    ): void {
        if ($this->userRepository->findById($userId) === null) {
            throw new LinkSessionEndedException();
        }

        $this->assertLinkable($userId, $provider, $providerId);

        $unlinked = $this->findUnlinked($userId, $provider, $providerId);
        $this->store($provider, $providerId, $userId);

        if ($unlinked !== null) {
            $this->unlinkedRepository->delete($unlinked);
        }
    }

    private function store(
        OAuthProvider $provider,
        string $providerId,
        string $userId,
    ): void {
        $this->socialIdentityRepository->save(new SocialIdentity(
            $this->idFactory->create(),
            $provider,
            $providerId,
            $userId,
            new DateTimeImmutable(),
        ));
    }

    private function assertLinkable(
        string $userId,
        OAuthProvider $provider,
        string $providerId,
    ): void {
        $existing = $this->socialIdentityRepository
            ->findByProviderAndProviderId($provider, $providerId);
        if ($existing !== null) {
            throw $existing->getUserId() === $userId
                ? new ProviderAlreadyLinkedException()
                : new ProviderAccountAlreadyLinkedException();
        }

        if (
            $this->socialIdentityRepository
                ->findByUserIdAndProvider($userId, $provider) !== null
        ) {
            throw new ProviderAlreadyLinkedException();
        }
    }

    private function findUnlinked(
        string $userId,
        OAuthProvider $provider,
        string $providerId,
    ): ?UnlinkedSocialIdentity {
        return $this->unlinkedRepository->findByUserAndProviderAccount(
            $userId,
            $provider,
            $providerId,
        );
    }
}
