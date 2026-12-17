<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Application\Command\CancelEmailChangeCommand;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Entity\UserInterface;

final class CancelEmailChangeCommandFactory implements
    CancelEmailChangeCommandFactoryInterface
{
    #[\Override]
    public function create(
        UserInterface $user,
        EmailChangeRequest $request
    ): CancelEmailChangeCommand {
        return new CancelEmailChangeCommand($user, $request);
    }
}
