<?php

declare(strict_types=1);

namespace App\OAuth\Application\Service;

use App\OAuth\Application\Factory\OAuthProviderFactory;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\LastSignInMethodException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\User\Application\Factory\IdFactoryInterface;
use DateTimeImmutable;
use Throwable;

final readonly class SocialIdentityUnlinker
{
    public function __construct(
        private SocialIdentityRepositoryInterface $socialIdentityRepository,
        private UnlinkedSocialIdentityRepositoryInterface $unlinkedRepository,
        private IdFactoryInterface $idFactory,
        private OAuthProviderFactory $providerFactory,
    ) {
    }

    /**
     * Checks that the provider can be removed, without changing anything.
     * Callers run it before any step that consumes a credential, so a refused
     * unlink never burns a second-factor or recovery code.
     *
     * Refuses to remove the last way to sign in: the only identity of a user
     * who has no password they know.
     *
     * @throws SocialIdentityNotFoundException
     * @throws LastSignInMethodException
     */
    public function assertUnlinkable(
        string $userId,
        string $providerName,
        bool $userKnowsPassword,
    ): SocialIdentity {
        $identity = $this->findIdentity($userId, $providerName);

        if (!$userKnowsPassword && $this->countIdentities($userId) < 2) {
            throw new LastSignInMethodException();
        }

        return $identity;
    }

    /**
     * Removes the provider from the user and remembers the unlink, so that a
     * later sign-in does not silently attach it again. The identity and the
     * record of the unlink are written in one flush.
     *
     * The count of `assertUnlinkable` is only a fast path; two concurrent
     * unlinks can both pass it, so the guard is enforced again after the
     * removal and the identity is put back when the user would be left with
     * no way to sign in.
     *
     * @return string the unlinked provider name
     *
     * @throws SocialIdentityNotFoundException
     * @throws LastSignInMethodException
     */
    public function unlink(
        string $userId,
        string $providerName,
        bool $userKnowsPassword,
    ): string {
        $identity = $this->assertUnlinkable($userId, $providerName, $userKnowsPassword);
        $record = $this->recordOf($identity);

        $this->socialIdentityRepository->removeAndRecordUnlink($identity, $record);
        if (!$userKnowsPassword) {
            $this->assertAWayToSignInRemains($identity, $record);
        }

        return (string) $identity->getProvider();
    }

    private function findIdentity(string $userId, string $providerName): SocialIdentity
    {
        $name = trim($providerName);
        $identity = $name === '' ? null : $this->socialIdentityRepository
            ->findByUserIdAndProvider($userId, $this->providerFactory->create($name));

        return $identity ?? throw new SocialIdentityNotFoundException();
    }

    private function recordOf(SocialIdentity $identity): UnlinkedSocialIdentity
    {
        return $this->unlinkedRepository->findByUserAndProviderAccount(
            $identity->getUserId(),
            $identity->getProvider(),
            $identity->getProviderId(),
        ) ?? new UnlinkedSocialIdentity(
            $this->idFactory->create(),
            $identity->getProvider(),
            $identity->getProviderId(),
            $identity->getUserId(),
            new DateTimeImmutable(),
        );
    }

    /**
     * Puts the identity back when the user would be left without a way to
     * sign in, or when that cannot be told because the count failed.
     */
    private function assertAWayToSignInRemains(
        SocialIdentity $identity,
        UnlinkedSocialIdentity $record,
    ): void {
        try {
            $remaining = $this->countIdentities($identity->getUserId());
        } catch (Throwable $error) {
            $this->restore($identity, $record);

            throw $error;
        }

        if ($remaining === 0) {
            $this->restore($identity, $record);

            throw new LastSignInMethodException();
        }
    }

    private function restore(
        SocialIdentity $identity,
        UnlinkedSocialIdentity $record,
    ): void {
        $restored = new SocialIdentity(
            $identity->getId(),
            $identity->getProvider(),
            $identity->getProviderId(),
            $identity->getUserId(),
            $identity->getCreatedAt(),
        );
        $restored->touchLastUsed($identity->getLastUsedAt());

        $this->socialIdentityRepository->restoreAndForgetUnlink($restored, $record);
    }

    private function countIdentities(string $userId): int
    {
        return count($this->socialIdentityRepository->findByUserId($userId));
    }
}
