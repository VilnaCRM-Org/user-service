<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Stub;

use App\Shared\Application\Bus\Idempotency\IdempotentMessageInterface;

final readonly class IdempotentTestMessage implements IdempotentMessageInterface
{
    public function __construct(private string $key)
    {
    }

    #[\Override]
    public function idempotencyKey(): string
    {
        return $this->key;
    }
}
