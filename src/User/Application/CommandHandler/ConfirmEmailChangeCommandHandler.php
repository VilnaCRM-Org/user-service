<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Application\Provider\CurrentTimestampProviderInterface;
use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\User\Application\Command\ConfirmEmailChangeCommand;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Application\Service\OtherSessionsRevoker;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Exception\DuplicateEmailException;
use App\User\Domain\Exception\EmailChangeTokenExpiredException;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;

final readonly class ConfirmEmailChangeCommandHandler implements CommandHandlerInterface
{
    public function __construct(
        private EventBusInterface $eventBus,
        private EventIdFactoryInterface $eventIdFactory,
        private UserRepositoryInterface $userRepository,
        private EmailChangeRequestRepositoryInterface $requestRepository,
        private UserUpdateEventFactoryInterface $userUpdateEventFactory,
        private CurrentTimestampProviderInterface $currentTimestampProvider,
        private OtherSessionsRevoker $sessionsRevoker,
    ) {
    }

    public function __invoke(ConfirmEmailChangeCommand $command): void
    {
        $this->rejectExpired($command);
        $this->assertAddressIsFree($command->user, $command->request->getNewEmail());

        $this->completeChange($command->user, $command->request->getNewEmail());
    }

    /**
     * The confirm call is public and has no session of its own, so no session id
     * can match and every session and refresh token of the user is revoked: the
     * e-mail is a recovery identifier and an attacker may hold a session.
     */
    private function completeChange(UserInterface $user, string $newEmail): void
    {
        $eventId = $this->eventIdFactory->generate();
        $previousEmail = $user->getEmail();
        $changed = $user->completeEmailChange(
            $newEmail,
            $eventId,
            $this->userUpdateEventFactory
        );
        $this->userRepository->save($user);
        $this->requestRepository->deleteByUserId($user->getId());

        $this->eventBus->publish(
            $changed,
            $this->userUpdateEventFactory
                ->createUserUpdated($user, $previousEmail, false, $eventId),
            $this->sessionsRevoker->revoke($user->getId(), '', 'email_change', $eventId)
        );
    }

    private function rejectExpired(ConfirmEmailChangeCommand $command): void
    {
        if (!$command->request->isExpired($this->now())) {
            return;
        }

        $command->user->cancelEmailChange();
        $this->userRepository->save($command->user);
        $this->requestRepository->deleteByUserId($command->user->getId());

        throw new EmailChangeTokenExpiredException();
    }

    private function assertAddressIsFree(UserInterface $user, string $newEmail): void
    {
        foreach ($this->userRepository->findByEmailCaseInsensitive($newEmail) as $other) {
            if ($other->getId() !== $user->getId()) {
                $this->discardPendingChange($user);

                throw new DuplicateEmailException($newEmail);
            }
        }
    }

    // The resolver already consumed the token, so a pending address left behind
    // would have no request that could ever confirm or cancel it.
    private function discardPendingChange(UserInterface $user): void
    {
        $user->cancelEmailChange();
        $this->userRepository->save($user);
        $this->requestRepository->deleteByUserId($user->getId());
    }

    private function now(): DateTimeImmutable
    {
        return new DateTimeImmutable('@' . $this->currentTimestampProvider->currentTimestamp());
    }
}
