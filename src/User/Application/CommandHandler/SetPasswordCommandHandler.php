<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Domain\Collection\DomainEventCollection;
use App\User\Application\Command\SetPasswordCommand;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Application\Service\OtherSessionsRevoker;
use App\User\Application\Validator\StepUpAuthenticationValidator;
use App\User\Domain\Contract\PasswordHasherInterface;
use App\User\Domain\Exception\PasswordAlreadySetException;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;

/**
 * Lets an account whose password its owner never knew (social sign-in) set a
 * first password. Proof of identity is a recent sign-in plus the second factor
 * when enabled; the account must not already have a known password.
 */
final readonly class SetPasswordCommandHandler implements CommandHandlerInterface
{
    public function __construct(
        private EventBusInterface $eventBus,
        private PasswordHasherInterface $passwordHasher,
        private EventIdFactoryInterface $eventIdFactory,
        private UserRepositoryInterface $userRepository,
        private UserUpdateEventFactoryInterface $userUpdateEventFactory,
        private StepUpAuthenticationValidator $stepUpValidator,
        private OtherSessionsRevoker $otherSessionsRevoker,
    ) {
    }

    public function __invoke(SetPasswordCommand $command): void
    {
        $user = $command->user;

        // Checked first so a rejected request does not burn the user's TOTP code.
        if ($user->hasPassword()) {
            throw new PasswordAlreadySetException();
        }

        $this->stepUpValidator->assertStepUp(
            $user,
            $command->currentSessionId,
            $command->twoFactorCode
        );

        $eventId = $this->eventIdFactory->generate();
        $events = $user->setInitialPassword(
            $this->passwordHasher->hash($command->newPassword),
            $eventId,
            $this->userUpdateEventFactory
        );
        $this->userRepository->save($user);

        $this->eventBus->publish(...$this->withFollowUpEvents($events, $command, $eventId));
    }

    private function withFollowUpEvents(
        DomainEventCollection $events,
        SetPasswordCommand $command,
        string $eventId
    ): DomainEventCollection {
        $user = $command->user;

        return $events
            ->add($this->userUpdateEventFactory->createUserUpdated($user, null, false, $eventId))
            ->add($this->otherSessionsRevoker->revoke(
                $user->getId(),
                $command->currentSessionId,
                'password_change',
                $eventId
            ));
    }
}
