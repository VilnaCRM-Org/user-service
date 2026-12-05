<?php

declare(strict_types=1);

namespace App\Shared\Domain\Repository;

interface ProcessedMessageRepositoryInterface
{
    public function hasProcessed(string $messageType, string $messageId): bool;

    /**
     * Records the message as processed; recording the same message again is a no-op.
     */
    public function markProcessed(string $messageType, string $messageId): void;
}
