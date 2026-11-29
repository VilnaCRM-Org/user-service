<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

use App\User\Application\Query\FindUserByEmailQueryHandlerInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\DuplicateEmailException;
use App\User\Domain\Repository\UserRepositoryInterface;

use Symfony\Component\HttpKernel\Exception\ConflictHttpException;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;

final readonly class PasskeyUserResolver
{
    public function __construct(
        private UserRepositoryInterface $userRepository,
        private FindUserByEmailQueryHandlerInterface $findUserByEmailQueryHandler
    ) {
    }

    /**
     * An ambiguous (case-insensitive duplicate) email is treated as "no user",
     * like the password sign-in flow, so the options response keeps the same
     * shape for known and unknown accounts.
     */
    public function findUserIdByEmail(string $email): ?string
    {
        try {
            $user = $this->findUserByEmailQueryHandler->find($email);
        } catch (DuplicateEmailException) {
            return null;
        }

        return $user instanceof User ? $user->getId() : null;
    }

    /**
     * An ambiguous email is already taken, so it is reported as a conflict.
     */
    public function assertEmailIsAvailable(string $email): void
    {
        try {
            $user = $this->findUserByEmailQueryHandler->find($email);
        } catch (DuplicateEmailException) {
            throw new ConflictHttpException('Email is already registered.');
        }

        if ($user !== null) {
            throw new ConflictHttpException('Email is already registered.');
        }
    }

    /**
     * A concurrent sign-up of the same email can pass the availability check
     * and then hit the unique index, which is reported like the check itself.
     */
    public function save(User $user): void
    {
        try {
            $this->userRepository->save($user);
        } catch (DuplicateEmailException $exception) {
            throw new ConflictHttpException('Email is already registered.', $exception);
        }
    }

    public function delete(User $user): void
    {
        $this->userRepository->delete($user);
    }

    public function resolveAuthenticated(string $userId): User
    {
        $user = $this->userRepository->findById($userId);

        if (!$user instanceof User) {
            throw new UnauthorizedHttpException('Bearer', 'Authentication required.');
        }

        return $user;
    }

    public function resolveCredentialOwner(string $userId): User
    {
        $user = $this->userRepository->findById($userId);

        if (!$user instanceof User) {
            throw new UnauthorizedHttpException('Bearer', 'Invalid passkey credential.');
        }

        return $user;
    }
}
