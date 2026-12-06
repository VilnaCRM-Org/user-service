<?php

declare(strict_types=1);

namespace App\Shared\Domain\Repository;

use App\Shared\Domain\ValueObject\ClaimResult;

interface ProcessedMessageRepositoryInterface
{
    /**
     * Atomically takes the right to process a message for a limited lease.
     */
    public function claim(string $messageType, string $messageId): ClaimResult;

    /**
     * Marks a claimed message as processed for the retention period.
     */
    public function complete(string $messageType, string $messageId): void;

    /**
     * Gives a claim up, unless the message is already processed, so it can be retried.
     */
    public function release(string $messageType, string $messageId): void;
}
