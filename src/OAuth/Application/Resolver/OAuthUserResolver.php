<?php

declare(strict_types=1);

namespace App\OAuth\Application\Resolver;

use App\OAuth\Application\DTO\OAuthResolvedUser;
use App\OAuth\Application\Factory\OAuthUserFactory;
use App\OAuth\Application\Service\SocialIdentityLinker;
use App\OAuth\Domain\Exception\UnconfirmedAccountLinkException;
use App\OAuth\Domain\Exception\UnverifiedProviderEmailException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Domain\ValueObject\OAuthUserProfile;
use App\User\Application\Query\FindUserByEmailQueryHandlerInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\UserNotFoundException;
use App\User\Domain\Repository\UserRepositoryInterface;

/**
 * @psalm-api
 */
final readonly class OAuthUserResolver implements OAuthUserResolverInterface
{
    public function __construct(
        private SocialIdentityRepositoryInterface $socialIdentityRepository,
        private UserRepositoryInterface $userRepository,
        private FindUserByEmailQueryHandlerInterface $findUserByEmailQueryHandler,
        private OAuthUserFactory $oauthUserFactory,
        private SocialIdentityLinker $socialIdentityLinker,
    ) {
    }

    #[\Override]
    public function resolve(
        OAuthProvider $provider,
        OAuthUserProfile $profile,
    ): OAuthResolvedUser {
        $resolved = $this->resolveExistingIdentity($provider, $profile->providerId);

        if ($resolved !== null) {
            return $resolved;
        }

        if (!$profile->emailVerified) {
            throw new UnverifiedProviderEmailException((string) $provider);
        }

        $user = $this->findUserByProfileEmail($profile->email);

        if ($user instanceof User) {
            return $this->handleAutoLink($user, $provider, $profile);
        }

        return $this->handleNewUser($provider, $profile);
    }

    private function resolveExistingIdentity(
        OAuthProvider $provider,
        string $providerId,
    ): ?OAuthResolvedUser {
        $identity = $this->socialIdentityRepository
            ->findByProviderAndProviderId($provider, $providerId);

        if ($identity === null) {
            return null;
        }

        $this->socialIdentityLinker->touch($identity);

        $user = $this->userRepository->findById($identity->getUserId());

        if (!$user instanceof User) {
            throw new UserNotFoundException();
        }

        return new OAuthResolvedUser($user, false);
    }

    private function handleAutoLink(
        User $user,
        OAuthProvider $provider,
        OAuthUserProfile $profile,
    ): OAuthResolvedUser {
        if (!$user->isConfirmed()) {
            throw new UnconfirmedAccountLinkException();
        }

        $this->socialIdentityLinker->link(
            $provider,
            $profile->providerId,
            $user->getId(),
        );

        return new OAuthResolvedUser($user, false);
    }

    private function findUserByProfileEmail(string $email): ?User
    {
        $user = $this->findUserByEmailQueryHandler->find($email);

        return $user instanceof User ? $user : null;
    }

    private function handleNewUser(
        OAuthProvider $provider,
        OAuthUserProfile $profile,
    ): OAuthResolvedUser {
        $user = $this->oauthUserFactory->create($profile);
        $this->userRepository->save($user);

        $this->socialIdentityLinker->link(
            $provider,
            $profile->providerId,
            $user->getId(),
        );

        return new OAuthResolvedUser($user, true);
    }
}
