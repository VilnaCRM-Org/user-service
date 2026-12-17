<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Application\Message\UserRegisteredMessage;
use Symfony\Component\Uid\Factory\UuidFactory;

/**
 * Derives the id of the registration event from the idempotency key of the message.
 *
 * A second publication of the event, for example by a worker that stalled past its lease,
 * carries the same id. Consumers de-duplicate the event by the key "eventClass:eventId".
 */
final readonly class UserRegisteredEventIdFactory
{
    private const NAMESPACE = 'b5d2c8a4-3f61-4e7b-9a0d-2c8e1f47a6d3';

    public function __construct(private UuidFactory $uuidFactory)
    {
    }

    public function create(UserRegisteredMessage $message): string
    {
        return $this->uuidFactory
            ->nameBased(self::NAMESPACE)
            ->create($message->idempotencyKey())
            ->toRfc4122();
    }
}
