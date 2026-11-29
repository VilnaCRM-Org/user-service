<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

use App\User\Application\Query\FindUserByEmailQueryHandlerInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\DuplicateEmailException;
use Symfony\Component\HttpKernel\Exception\ConflictHttpException;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;

/**
 * Resolves the authenticated user from an email for authenticated 2FA flows.
 *
 * Centralizes the auth-deny behavior so every 2FA handler treats a missing
 * user and an ambiguous (duplicate) email identically, instead of leaking a
 * duplicate-email lookup as an HTTP 500.
 */
final readonly class AuthenticatedUserResolver
{
    public function __construct(
        private FindUserByEmailQueryHandlerInterface $findUserByEmailQueryHandler,
    ) {
    }

    public function resolve(string $email): User
    {
        try {
            $user = $this->findUserByEmailQueryHandler->find($email);
        } catch (DuplicateEmailException) {
            throw new UnauthorizedHttpException('Bearer', 'Authentication required.');
        }

        if (!$user instanceof User) {
            throw new UnauthorizedHttpException('Bearer', 'Authentication required.');
        }

        return $user;
    }

    /**
     * Resolves a user that started 2FA setup and has not enabled 2FA yet.
     *
     * Confirming setup is a one-time step: once 2FA is enabled it is refused
     * the same way setup is, so it cannot be replayed to mint extra recovery codes.
     */
    public function resolveWithPendingTwoFactorSetup(string $email): User
    {
        $user = $this->resolve($email);

        if ($user->isTwoFactorEnabled()) {
            throw new ConflictHttpException(User::TWO_FACTOR_ALREADY_ENABLED_MESSAGE);
        }

        if ($user->getTwoFactorSecret() === null) {
            throw new UnauthorizedHttpException(
                'Bearer',
                User::TWO_FACTOR_SETUP_NOT_INITIATED_MESSAGE
            );
        }

        return $user;
    }
}
