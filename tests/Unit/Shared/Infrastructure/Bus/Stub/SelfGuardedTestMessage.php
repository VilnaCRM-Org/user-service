<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Stub;

use App\Shared\Application\Bus\Idempotency\SelfGuardedMessageInterface;

final readonly class SelfGuardedTestMessage implements SelfGuardedMessageInterface
{
    private const KEY = 'self-guarded';

    #[\Override]
    public function idempotencyKey(): string
    {
        return self::KEY;
    }
}
