<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Event;

use App\Shared\Domain\Bus\Event\DomainEvent;

/**
 * What the events of a social identity change share: whose account, which provider
 * and the session that made the change.
 */
abstract class SocialIdentityDomainEvent extends OAuthDomainEvent
{
    final public function __construct(
        public readonly string $userId,
        public readonly string $provider,
        public readonly string $sessionId,
        string $eventId,
        ?string $occurredOn = null
    ) {
        parent::__construct($eventId, $occurredOn);
    }

    /**
     * @param array<string, string> $body
     *
     * @return static
     */
    #[\Override]
    public static function fromPrimitives(
        array $body,
        string $eventId,
        string $occurredOn
    ): DomainEvent {
        return new static(
            $body['userId'],
            $body['provider'],
            $body['sessionId'],
            $eventId,
            $occurredOn
        );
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
