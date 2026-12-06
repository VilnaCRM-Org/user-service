<?php

declare(strict_types=1);

namespace App\Shared\Domain\Repository;

use App\Shared\Domain\ValueObject\Claim;

interface ProcessedMessageRepositoryInterface
{
    /**
     * Atomically takes the right to process a message for a limited lease.
     *
     * A claimed result carries the token that fences the claim.
     */
    public function claim(string $messageType, string $messageId): Claim;

    /**
     * Marks a message processed for the retention period, only while the token still owns the claim.
     */
    public function complete(string $messageType, string $messageId, string $token): void;

    /**
     * Gives a claim up so the message can be retried, only while the token still owns it.
     */
    public function release(string $messageType, string $messageId, string $token): void;
}
