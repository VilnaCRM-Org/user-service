<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Application\Command\ConfirmEmailChangeCommand;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Entity\UserInterface;

interface ConfirmEmailChangeCommandFactoryInterface
{
    public function create(
        UserInterface $user,
        EmailChangeRequest $request
    ): ConfirmEmailChangeCommand;
}
