<?php

declare(strict_types=1);

namespace App\User\Application\MutationInput;

final readonly class SetPasswordMutationInput implements MutationInput
{
    public function __construct(
        public ?string $newPassword = null,
        public ?string $twoFactorCode = null,
    ) {
    }
}
