<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Event\Async;

use App\Shared\Application\Bus\Idempotency\IdempotentMessageInterface;
use App\Shared\Domain\Bus\Event\DomainEvent;

/**
 * Envelope for domain events sent via Symfony Messenger
 *
 * Contains serialized event data for transport over SQS.
 * Uses DomainEvent::toPrimitives() for serialization and
 * DomainEvent::fromPrimitives() for deserialization.
 */
final readonly class DomainEventEnvelope implements IdempotentMessageInterface
{
    /**
     * @param class-string<DomainEvent> $eventClass
     * @param array<string, string|object> $body
     */
    public function __construct(
        private string $eventClass,
        private array $body,
        private string $eventId,
        private string $occurredOn
    ) {
    }

    public static function fromEvent(DomainEvent $event): self
    {
        $factory = new DomainEventEnvelopeFactory();

        return $factory->createFromEvent($event);
    }

    public function toEvent(): DomainEvent
    {
        $eventClass = $this->eventClass;

        return $eventClass::fromPrimitives(
            $this->body,
            $this->eventId,
            $this->occurredOn
        );
    }

    /**
     * @return class-string<DomainEvent>
     */
    public function eventClass(): string
    {
        return $this->eventClass;
    }

    /**
     * @return array<string, string|object>
     */
    public function body(): array
    {
        return $this->body;
    }

    public function eventId(): string
    {
        return $this->eventId;
    }

    #[\Override]
    public function idempotencyKey(): string
    {
        return $this->eventClass . ':' . $this->eventId;
    }

    public function occurredOn(): string
    {
        return $this->occurredOn;
    }
}
