<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Application\Command\CancelEmailChangeCommand;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Entity\UserInterface;

interface CancelEmailChangeCommandFactoryInterface
{
    public function create(
        UserInterface $user,
        EmailChangeRequest $request
    ): CancelEmailChangeCommand;
}
