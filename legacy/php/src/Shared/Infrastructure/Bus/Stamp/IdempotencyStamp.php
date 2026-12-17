<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Stamp;

use Symfony\Component\Messenger\Stamp\StampInterface;

final readonly class IdempotencyStamp implements StampInterface
{
    public function __construct(public string $key)
    {
    }
}
