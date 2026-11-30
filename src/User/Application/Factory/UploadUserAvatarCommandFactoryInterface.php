<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Application\Command\UploadUserAvatarCommand;
use App\User\Domain\Entity\UserInterface;

interface UploadUserAvatarCommandFactoryInterface
{
    public function create(UserInterface $user, string $contents): UploadUserAvatarCommand;
}
