<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Stub;

use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Shared\Domain\ValueObject\Claim;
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

    /**
     * @var array<string, string>
     */
    private array $tokens = [];

    private bool $failOnComplete = false;

    private int $claims = 0;

    public function failOnComplete(): void
    {
        $this->failOnComplete = true;
    }

    #[\Override]
    public function claim(string $messageType, string $messageId): Claim
    {
        ++$this->claims;
        $key = $messageType . ':' . $messageId;

        if (!isset($this->records[$key])) {
            $this->records[$key] = self::PROCESSING;
            $this->tokens[$key] = 'token-' . $this->claims;

            return new Claim(ClaimResult::Claimed, $this->tokens[$key]);
        }

        return $this->records[$key] === self::DONE
            ? new Claim(ClaimResult::AlreadyProcessed)
            : new Claim(ClaimResult::Busy);
    }

    #[\Override]
    public function complete(string $messageType, string $messageId, string $token): void
    {
        if ($this->failOnComplete) {
            throw new RuntimeException('mongo is down');
        }

        $key = $messageType . ':' . $messageId;

        if (($this->tokens[$key] ?? null) === $token) {
            $this->records[$key] = self::DONE;
        }
    }

    #[\Override]
    public function release(string $messageType, string $messageId, string $token): void
    {
        $key = $messageType . ':' . $messageId;

        if (($this->tokens[$key] ?? null) === $token && $this->records[$key] === self::PROCESSING) {
            unset($this->records[$key], $this->tokens[$key]);
        }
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
