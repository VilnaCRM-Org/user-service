<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Event;

use App\Shared\Domain\Bus\Event\DomainEvent;

final class SocialIdentityUnlinkedEvent extends SocialIdentityDomainEvent
{
    /**
     * @param array<string, string> $body
     *
     * @return self
     */
    #[\Override]
    public static function fromPrimitives(
        array $body,
        string $eventId,
        string $occurredOn
    ): DomainEvent {
        return new self(
            $body['userId'],
            $body['provider'],
            $body['sessionId'],
            $eventId,
            $occurredOn
        );
    }

    /**
     * @psalm-return 'oauth.social_identity_unlinked'
     */
    #[\Override]
    public static function eventName(): string
    {
        return 'oauth.social_identity_unlinked';
    }
}
