<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Stub;

use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use RuntimeException;

final class InMemoryProcessedMessageRepository implements ProcessedMessageRepositoryInterface
{
    /**
     * @var array<string, true>
     */
    private array $records = [];

    private bool $failOnMark = false;

    public function failOnMark(): void
    {
        $this->failOnMark = true;
    }

    #[\Override]
    public function hasProcessed(string $messageType, string $messageId): bool
    {
        return isset($this->records[$messageType . ':' . $messageId]);
    }

    #[\Override]
    public function markProcessed(string $messageType, string $messageId): void
    {
        if ($this->failOnMark) {
            throw new RuntimeException('mongo is down');
        }

        $this->records[$messageType . ':' . $messageId] = true;
    }

    public function count(): int
    {
        return count($this->records);
    }
}
