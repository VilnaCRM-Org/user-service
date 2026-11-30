<?php

declare(strict_types=1);

namespace App\User\Application\MutationInput;

use App\User\Domain\Contract\CurrentUserIdAwareInterface;

final readonly class UpdateUserMutationInput implements
    MutationInput,
    CurrentUserIdAwareInterface
{
    public function __construct(
        public ?string $password = null,
        public ?string $initials = null,
        public ?string $email = null,
        public ?string $newPassword = null,
        public ?string $userId = null,
        public ?string $twoFactorCode = null,
    ) {
    }

    #[\Override]
    public function currentUserId(): ?string
    {
        return $this->userId;
    }
}
