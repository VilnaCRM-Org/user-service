<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Event;

/**
 * What the events of a social identity change share: whose account, which provider
and the session that made the change.
 */
abstract class SocialIdentityDomainEvent extends OAuthDomainEvent
{
    public function __construct(
        public readonly string $userId,
        public readonly string $provider,
        public readonly string $sessionId,
        string $eventId,
        ?string $occurredOn = null
    ) {
        parent::__construct($eventId, $occurredOn);
    }

    /**
     * @return array<string, string>
     *
     * @psalm-return array{userId: string, provider: string, sessionId: string}
     */
    #[\Override]
    public function toPrimitives(): array
    {
        return [
            'userId' => $this->userId,
            'provider' => $this->provider,
            'sessionId' => $this->sessionId,
        ];
    }
}
