<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Application\Command\UploadUserAvatarCommand;
use App\User\Domain\Entity\UserInterface;

final class UploadUserAvatarCommandFactory implements UploadUserAvatarCommandFactoryInterface
{
    #[\Override]
    public function create(UserInterface $user, string $contents): UploadUserAvatarCommand
    {
        return new UploadUserAvatarCommand($user, $contents);
    }
}
