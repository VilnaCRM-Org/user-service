<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Application\Command\RemoveUserAvatarCommand;
use App\User\Domain\Entity\UserInterface;

interface RemoveUserAvatarCommandFactoryInterface
{
    public function create(UserInterface $user): RemoveUserAvatarCommand;
}
