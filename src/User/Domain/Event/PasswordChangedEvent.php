<?php

declare(strict_types=1);

namespace App\User\Domain\Event;

use App\Shared\Domain\Bus\Event\DomainEvent;

final class PasswordChangedEvent extends PasswordDomainEvent
{
    public function __construct(
        public readonly ?string $userId,
        public readonly string $email,
        string $eventId,
        ?string $occurredOn = null
    ) {
        parent::__construct($eventId, $occurredOn);
    }

    /**
     * A password.changed event serialized before the owner id was added has
     * no userId, so it is read as an event without an owner.
     *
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
            $body['userId'] ?? null,
            $body['email'],
            $eventId,
            $occurredOn
        );
    }

    /**
     * @psalm-return 'password.changed'
     */
    #[\Override]
    public static function eventName(): string
    {
        return 'password.changed';
    }

    /**
     * @return array<string>
     *
     * @psalm-return array{userId: string|null, email: string}
     */
    #[\Override]
    public function toPrimitives(): array
    {
        return [
            'userId' => $this->userId,
            'email' => $this->email,
        ];
    }
}
