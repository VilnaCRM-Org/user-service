<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Domain\Collection\DomainEventCollection;
use App\User\Application\Command\UpdateUserCommand;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Application\Service\OtherSessionsRevoker;
use App\User\Application\Validator\UpdateUserAuthorizationValidator;
use App\User\Domain\Contract\PasswordHasherInterface;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Domain\ValueObject\UserUpdate;

final readonly class UpdateUserCommandHandler implements CommandHandlerInterface
{
    public function __construct(
        private EventBusInterface $eventBus,
        private PasswordHasherInterface $passwordHasher,
        private EventIdFactoryInterface $eventIdFactory,
        private UserRepositoryInterface $userRepository,
        private UserUpdateEventFactoryInterface $userUpdateEventFactory,
        private UpdateUserAuthorizationValidator $authorizationValidator,
        private OtherSessionsRevoker $otherSessionsRevoker,
        private EmailChangeRequestRepositoryInterface $requestRepository,
    ) {
    }

    public function __invoke(UpdateUserCommand $command): void
    {
        $this->authorizationValidator->validate($command);

        $eventId = $this->eventIdFactory->generate();
        $events = $this->applyUpdate($command, $eventId);

        $this->eventBus->publish(...$this->appendRevocationEvent($command, $events, $eventId));
    }

    private function applyUpdate(UpdateUserCommand $command, string $eventId): DomainEventCollection
    {
        $user = $command->user;
        $update = $command->updateData;
        $previousEmail = $user->getEmail();
        $previousInitials = $user->getInitials();

        $events = $user->update(
            $update,
            $this->hashNewPassword($update),
            $eventId,
            $this->userUpdateEventFactory
        );

        $this->userRepository->save($user);
        $this->dropWithdrawnEmailChange($user, $update);

        return $events->add($this->userUpdateEventFactory->createUserUpdated(
            $user,
            $previousEmail !== $user->getEmail() ? $previousEmail : null,
            $previousInitials !== $user->getInitials(),
            $eventId
        ));
    }

    // Submitting the current address withdraws a pending change in the entity;
    // its stored request must go too or it could still be confirmed.
    private function dropWithdrawnEmailChange(UserInterface $user, UserUpdate $update): void
    {
        if (!$user->isEmailChange($update->newEmail)) {
            $this->requestRepository->deleteByUserId($user->getId());
        }
    }

    private function appendRevocationEvent(
        UpdateUserCommand $command,
        DomainEventCollection $events,
        string $eventId
    ): DomainEventCollection {
        if (!$command->updateData->changesPassword()) {
            return $events;
        }

        return $events->add($this->otherSessionsRevoker->revoke(
            $command->user->getId(),
            $command->currentSessionId,
            'password_change',
            $eventId
        ));
    }

    private function hashNewPassword(UserUpdate $update): ?string
    {
        if (!$update->changesPassword()) {
            return null;
        }

        return $this->passwordHasher->hash((string) $update->newPassword);
    }
}
