<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Stub;

use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Shared\Domain\ValueObject\ClaimResult;
use RuntimeException;

final class InMemoryProcessedMessageRepository implements ProcessedMessageRepositoryInterface
{
    private const PROCESSING = 'processing';
    private const DONE = 'done';

    /**
     * @var array<string, string>
     */
    private array $records = [];

    private bool $failOnComplete = false;

    private int $claims = 0;

    public function failOnComplete(): void
    {
        $this->failOnComplete = true;
    }

    #[\Override]
    public function claim(string $messageType, string $messageId): ClaimResult
    {
        ++$this->claims;
        $key = $messageType . ':' . $messageId;

        if (!isset($this->records[$key])) {
            $this->records[$key] = self::PROCESSING;

            return ClaimResult::Claimed;
        }

        return $this->records[$key] === self::DONE
            ? ClaimResult::AlreadyProcessed
            : ClaimResult::Busy;
    }

    #[\Override]
    public function complete(string $messageType, string $messageId): void
    {
        if ($this->failOnComplete) {
            throw new RuntimeException('mongo is down');
        }

        $this->records[$messageType . ':' . $messageId] = self::DONE;
    }

    #[\Override]
    public function release(string $messageType, string $messageId): void
    {
        unset($this->records[$messageType . ':' . $messageId]);
    }

    public function claimCount(): int
    {
        return $this->claims;
    }

    public function isDone(string $messageType, string $messageId): bool
    {
        return ($this->records[$messageType . ':' . $messageId] ?? null) === self::DONE;
    }

    public function isClaimed(string $messageType, string $messageId): bool
    {
        return isset($this->records[$messageType . ':' . $messageId]);
    }
}
