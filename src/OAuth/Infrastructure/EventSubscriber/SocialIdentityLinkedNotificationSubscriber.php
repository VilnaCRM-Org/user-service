<?php

declare(strict_types=1);

namespace App\OAuth\Infrastructure\EventSubscriber;

use App\OAuth\Domain\Event\SocialIdentityLinkedEvent;

/**
 * Tells the account owner that a new sign-in method was linked, so a link made
 * from a hijacked session does not go unnoticed.
 */
final readonly class SocialIdentityLinkedNotificationSubscriber extends
    SocialIdentityNotificationSubscriber
{
    public function __invoke(SocialIdentityLinkedEvent $event): void
    {
        $this->notifyOwner(
            $event->userId,
            $event->provider,
            'email.social_identity.linked'
        );
    }

    /**
     * @return array<string>
     *
     * @psalm-return list{SocialIdentityLinkedEvent::class}
     */
    #[\Override]
    public function subscribedTo(): array
    {
        return [SocialIdentityLinkedEvent::class];
    }
}
