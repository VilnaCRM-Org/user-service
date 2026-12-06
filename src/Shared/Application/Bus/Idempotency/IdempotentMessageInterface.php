<?php

declare(strict_types=1);

namespace App\Shared\Application\Bus\Idempotency;

interface IdempotentMessageInterface
{
    /**
     * The stable identifier of the message: every redelivery carries the same value.
     */
    public function idempotencyKey(): string;
}
