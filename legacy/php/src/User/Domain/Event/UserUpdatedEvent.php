<?php

declare(strict_types=1);

namespace App\User\Domain\Event;

use App\Shared\Domain\Bus\Event\DomainEvent;

final class UserUpdatedEvent extends AccountDomainEvent
{
    public function __construct(
        public readonly string $userId,
        public readonly string $email,
        public readonly ?string $previousEmail,
        public readonly bool $fullNameChanged,
        string $eventId,
        ?string $occurredOn = null
    ) {
        parent::__construct($eventId, $occurredOn);
    }

    /**
     * @param array<string, string|bool|null> $body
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
            $body['email'],
            $body['previousEmail'] ?? null,
            (bool) ($body['fullNameChanged'] ?? false),
            $eventId,
            $occurredOn
        );
    }

    /**
     * @psalm-return 'user.updated'
     */
    #[\Override]
    public static function eventName(): string
    {
        return 'user.updated';
    }

    /**
     * @return array<bool|string|null>
     *
     * @psalm-return array{userId: string, email: string, previousEmail: string|null, fullNameChanged: bool}
     */
    #[\Override]
    public function toPrimitives(): array
    {
        return [
            'userId' => $this->userId,
            'email' => $this->email,
            'previousEmail' => $this->previousEmail,
            'fullNameChanged' => $this->fullNameChanged,
        ];
    }
}
