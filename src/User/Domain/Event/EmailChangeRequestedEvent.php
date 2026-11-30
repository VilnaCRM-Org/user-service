<?php

declare(strict_types=1);

namespace App\User\Domain\Event;

use App\Shared\Domain\Bus\Event\DomainEvent;

final class EmailChangeRequestedEvent extends AccountDomainEvent
{
    public function __construct(
        public readonly string $userId,
        public readonly string $oldEmail,
        public readonly string $newEmail,
        string $eventId,
        ?string $occurredOn = null
    ) {
        parent::__construct($eventId, $occurredOn);
    }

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
            $body['oldEmail'],
            $body['newEmail'],
            $eventId,
            $occurredOn
        );
    }

    /**
     * @psalm-return 'email.change_requested'
     */
    #[\Override]
    public static function eventName(): string
    {
        return 'email.change_requested';
    }

    /**
     * @return array<string>
     *
     * @psalm-return array{userId: string, oldEmail: string, newEmail: string}
     */
    #[\Override]
    public function toPrimitives(): array
    {
        return [
            'userId' => $this->userId,
            'oldEmail' => $this->oldEmail,
            'newEmail' => $this->newEmail,
        ];
    }
}
