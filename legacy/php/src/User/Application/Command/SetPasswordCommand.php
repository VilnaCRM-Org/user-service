<?php

declare(strict_types=1);

namespace App\User\Application\Command;

use App\Shared\Domain\Bus\Command\CommandInterface;
use App\User\Domain\Entity\UserInterface;

final readonly class SetPasswordCommand implements CommandInterface
{
    public function __construct(
        public UserInterface $user,
        public string $newPassword,
        public string $currentSessionId,
        public ?string $twoFactorCode = null,
    ) {
    }
}
