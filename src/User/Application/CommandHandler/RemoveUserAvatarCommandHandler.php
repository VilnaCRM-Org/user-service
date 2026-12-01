<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\User\Application\Command\RemoveUserAvatarCommand;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Repository\UserRepositoryInterface;

final readonly class RemoveUserAvatarCommandHandler implements CommandHandlerInterface
{
    public function __construct(
        private AvatarStorageInterface $storage,
        private UserRepositoryInterface $userRepository,
    ) {
    }

    public function __invoke(RemoveUserAvatarCommand $command): void
    {
        $user = $command->user;
        $previousKey = $user->setAvatar(null, null);

        if ($previousKey === null) {
            return;
        }

        $this->userRepository->save($user);
        $this->storage->delete($previousKey);
    }
}
