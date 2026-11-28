<?php

declare(strict_types=1);

namespace App\OAuth\Application\Service;

use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\LastSignInMethodException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\User\Application\Factory\IdFactoryInterface;
use DateTimeImmutable;

final readonly class SocialIdentityUnlinker
{
    public function __construct(
        private SocialIdentityRepositoryInterface $socialIdentityRepository,
        private UnlinkedSocialIdentityRepositoryInterface $unlinkedRepository,
        private IdFactoryInterface $idFactory,
    ) {
    }

    /**
     * Removes the provider from the user and remembers the unlink, so that a
     * later sign-in does not silently attach it again.
     *
     * Refuses to remove the last way to sign in: the only identity of a user
     * who has no password they know.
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
        $name = strtolower(trim($providerName));
        $identity = $name === '' ? null : $this->socialIdentityRepository
            ->findByUserIdAndProvider($userId, new OAuthProvider($name));
        if ($identity === null) {
            throw new SocialIdentityNotFoundException();
        }

        if (!$userKnowsPassword && $this->countIdentities($userId) < 2) {
            throw new LastSignInMethodException();
        }

        $this->socialIdentityRepository->delete($identity);
        $this->unlinkedRepository->save(new UnlinkedSocialIdentity(
            $this->idFactory->create(),
            $identity->getProvider(),
            $identity->getProviderId(),
            $userId,
            new DateTimeImmutable(),
        ));

        return (string) $identity->getProvider();
    }

    private function countIdentities(string $userId): int
    {
        return count($this->socialIdentityRepository->findByUserId($userId));
    }
}
