<?php

declare(strict_types=1);

namespace App\User\Application\Message;

use App\Shared\Application\Bus\Idempotency\IdempotentMessageInterface;
use App\Shared\Application\DTO\BusEnvelope;

final readonly class PublishAccountNotificationMessage implements IdempotentMessageInterface
{
    public function __construct(public BusEnvelope $envelope)
    {
    }

    #[\Override]
    public function idempotencyKey(): string
    {
        return $this->envelope->id();
    }
}
