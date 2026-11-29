<?php

declare(strict_types=1);

namespace App\OAuth\Application\Service;

use App\OAuth\Application\Factory\OAuthProviderFactory;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\LastSignInMethodException;
use App\OAuth\Domain\Exception\SocialIdentityException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\User\Application\Factory\IdFactoryInterface;
use DateTimeImmutable;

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
     * Removes the provider from the user and remembers the unlink, so that a
     * later sign-in does not silently attach it again.
     *
     * Refuses to remove the last way to sign in: the only identity of a user
     * who has no password they know. The count before the delete is only a
     * fast path; two concurrent unlinks can both pass it, so the guard is
     * enforced again after the delete and the identity is put back when the
     * user would be left with no way to sign in.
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
        $identity = $this->findIdentity($userId, $providerName);

        if (!$userKnowsPassword && $this->countIdentities($userId) < 2) {
            throw new LastSignInMethodException();
        }

        $this->socialIdentityRepository->delete($identity);
        if (!$userKnowsPassword && $this->countIdentities($userId) === 0) {
            $this->restore($identity);

            throw new LastSignInMethodException();
        }

        $this->unlinkedRepository->save(new UnlinkedSocialIdentity(
            $this->idFactory->create(),
            $identity->getProvider(),
            $identity->getProviderId(),
            $userId,
            new DateTimeImmutable(),
        ));

        return (string) $identity->getProvider();
    }

    private function findIdentity(string $userId, string $providerName): SocialIdentity
    {
        $name = trim($providerName);
        $identity = $name === '' ? null : $this->socialIdentityRepository
            ->findByUserIdAndProvider($userId, $this->providerFactory->create($name));

        return $identity ?? throw new SocialIdentityNotFoundException();
    }

    private function restore(SocialIdentity $identity): void
    {
        try {
            $this->socialIdentityRepository->save(new SocialIdentity(
                $identity->getId(),
                $identity->getProvider(),
                $identity->getProviderId(),
                $identity->getUserId(),
                $identity->getCreatedAt(),
            ));
        } catch (SocialIdentityException $linkedAgain) {
            // A concurrent callback linked it again: the user keeps a sign-in method.
            unset($linkedAgain);
        }
    }

    private function countIdentities(string $userId): int
    {
        return count($this->socialIdentityRepository->findByUserId($userId));
    }
}
