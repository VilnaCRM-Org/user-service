<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Event;

final class SocialIdentityLinkedEvent extends SocialIdentityDomainEvent
{
    /**
     * @psalm-return 'oauth.social_identity_linked'
     */
    #[\Override]
    public static function eventName(): string
    {
        return 'oauth.social_identity_linked';
    }
}
