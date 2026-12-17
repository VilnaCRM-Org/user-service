<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\User\Application\Command\CancelEmailChangeCommand;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;

final readonly class CancelEmailChangeCommandHandler implements CommandHandlerInterface
{
    public function __construct(
        private EventBusInterface $eventBus,
        private EventIdFactoryInterface $eventIdFactory,
        private UserRepositoryInterface $userRepository,
        private EmailChangeRequestRepositoryInterface $requestRepository,
        private UserUpdateEventFactoryInterface $userUpdateEventFactory,
    ) {
    }

    public function __invoke(CancelEmailChangeCommand $command): void
    {
        $user = $command->user;

        $user->cancelEmailChange();
        $this->userRepository->save($user);
        $this->requestRepository->deleteByUserId($user->getId());

        $this->eventBus->publish(
            $this->userUpdateEventFactory->createUserUpdated(
                $user,
                null,
                false,
                $this->eventIdFactory->generate()
            )
        );
    }
}
