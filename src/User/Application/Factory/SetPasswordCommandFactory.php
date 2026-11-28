<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Application\Command\SetPasswordCommand;
use App\User\Domain\Entity\UserInterface;

final class SetPasswordCommandFactory implements
    SetPasswordCommandFactoryInterface
{
    #[\Override]
    public function create(
        UserInterface $user,
        string $newPassword,
        string $currentSessionId,
        ?string $twoFactorCode
    ): SetPasswordCommand {
        return new SetPasswordCommand(
            $user,
            $newPassword,
            $currentSessionId,
            $twoFactorCode
        );
    }
}
