<?php

declare(strict_types=1);

namespace App\User\Application\Validator;

use App\User\Application\Command\UpdateUserCommand;
use App\User\Domain\Contract\PasswordHasherInterface;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Exception\InvalidPasswordException;
use App\User\Domain\ValueObject\UserUpdate;

/**
 * Decides which proof an owner must give for an updateUser call.
 *
 * - initials: the authenticated owner session is enough;
 * - password change: the current password, and only for an account whose
 *   password its owner knows (the first password goes through setPassword);
 * - e-mail change: a recent sign-in plus the second factor when enabled
 *   (the change itself is only requested, see EmailChangeRequest);
 * - a current password that is sent is always verified.
 */
final readonly class UpdateUserAuthorizationValidator
{
    public function __construct(
        private PasswordHasherInterface $passwordHasher,
        private StepUpAuthenticationValidator $stepUpValidator,
    ) {
    }

    public function validate(UpdateUserCommand $command): void
    {
        $user = $command->user;
        $update = $command->updateData;

        $this->assertCurrentPassword($user, $update);

        if ($user->isEmailChange($update->newEmail)) {
            $this->stepUpValidator->assertStepUp(
                $user,
                $command->currentSessionId,
                $update->twoFactorCode
            );
        }
    }

    private function assertCurrentPassword(UserInterface $user, UserUpdate $update): void
    {
        if (!$update->changesPassword() && $update->oldPassword === null) {
            return;
        }

        if (!$this->isCurrentPasswordValid($user, $update->oldPassword)) {
            throw new InvalidPasswordException();
        }
    }

    private function isCurrentPasswordValid(UserInterface $user, ?string $oldPassword): bool
    {
        return $oldPassword !== null
            && $user->hasPassword()
            && $this->passwordHasher->verify($user->getPassword(), $oldPassword);
    }
}
