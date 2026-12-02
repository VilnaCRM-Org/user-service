<?php

declare(strict_types=1);

namespace App\User\Application\EventSubscriber;

use App\Shared\Domain\Bus\Event\DomainEventSubscriberInterface;
use App\User\Application\Factory\AccountNotificationFactory;
use App\User\Application\Message\PublishAccountNotificationMessage;
use App\User\Domain\Event\AllSessionsRevokedEvent;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\Event\PasswordChangedEvent;
use App\User\Domain\Event\PasswordResetConfirmedEvent;
use App\User\Domain\Event\TwoFactorDisabledEvent;
use App\User\Domain\Event\TwoFactorEnabledEvent;
use App\User\Domain\Event\UserUpdatedEvent;
use Symfony\Component\Messenger\MessageBusInterface;

/**
 * Queues one notification event for the owner of an account change.
 *
 * The subscriber only enqueues: the Kafka write happens in a worker, with
 * retries. If the queue itself is unavailable, the exception stops here, in
 * DefensiveEventSubscriberDecorator, which logs it and counts it, so the
 * operation that caused the event still succeeds.
 *
 * `ACCOUNT_NOTIFICATIONS_ENABLED` is a kill switch: while it is false nothing
 * is queued. It must stay false until notification-service filters by userId
 * (its issue #16), because before that every subscriber would receive every
 * user's notifications.
 */
final readonly class AccountNotificationEventSubscriber implements DomainEventSubscriberInterface
{
    public function __construct(
        private AccountNotificationFactory $notificationFactory,
        private MessageBusInterface $messageBus,
        private bool $enabled
    ) {
    }

    public function __invoke(
        PasswordChangedEvent|PasswordResetConfirmedEvent|EmailChangedEvent
        |UserUpdatedEvent|TwoFactorEnabledEvent|TwoFactorDisabledEvent
        |AllSessionsRevokedEvent $event
    ): void {
        if (!$this->enabled) {
            return;
        }

        $envelope = $this->notificationFactory->create($event);
        if ($envelope === null) {
            return;
        }

        $this->messageBus->dispatch(new PublishAccountNotificationMessage($envelope));
    }

    /**
     * @return array<string>
     *
     * @psalm-return list{
     *     PasswordChangedEvent::class,
     *     PasswordResetConfirmedEvent::class,
     *     EmailChangedEvent::class,
     *     UserUpdatedEvent::class,
     *     TwoFactorEnabledEvent::class,
     *     TwoFactorDisabledEvent::class,
     *     AllSessionsRevokedEvent::class
     * }
     */
    #[\Override]
    public function subscribedTo(): array
    {
        return [
            PasswordChangedEvent::class,
            PasswordResetConfirmedEvent::class,
            EmailChangedEvent::class,
            UserUpdatedEvent::class,
            TwoFactorEnabledEvent::class,
            TwoFactorDisabledEvent::class,
            AllSessionsRevokedEvent::class,
        ];
    }
}
