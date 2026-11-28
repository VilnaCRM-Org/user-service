<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Event;

/**
 * What the events of a social identity change share: whose account and which provider.
 */
abstract class SocialIdentityDomainEvent extends OAuthDomainEvent
{
    public function __construct(
        public readonly string $userId,
        public readonly string $provider,
        string $eventId,
        ?string $occurredOn = null
    ) {
        parent::__construct($eventId, $occurredOn);
    }

    /**
     * @return array<string>
     *
     * @psalm-return array{userId: string, provider: string}
     */
    #[\Override]
    public function toPrimitives(): array
    {
        return [
            'userId' => $this->userId,
            'provider' => $this->provider,
        ];
    }
}
