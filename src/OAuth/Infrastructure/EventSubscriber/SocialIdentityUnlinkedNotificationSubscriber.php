<?php

declare(strict_types=1);

namespace App\OAuth\Infrastructure\EventSubscriber;

use App\OAuth\Domain\Event\SocialIdentityUnlinkedEvent;

/**
 * Tells the account owner that a sign-in method was unlinked, so an unlink made
 * from a hijacked session does not go unnoticed.
 */
final readonly class SocialIdentityUnlinkedNotificationSubscriber extends
    SocialIdentityNotificationSubscriber
{
    public function __invoke(SocialIdentityUnlinkedEvent $event): void
    {
        $this->notifyOwner(
            $event->userId,
            $event->provider,
            'email.social_identity.unlinked'
        );
    }

    /**
     * @return array<string>
     *
     * @psalm-return list{SocialIdentityUnlinkedEvent::class}
     */
    #[\Override]
    public function subscribedTo(): array
    {
        return [SocialIdentityUnlinkedEvent::class];
    }
}
