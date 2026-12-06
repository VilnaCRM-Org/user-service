<?php

declare(strict_types=1);

namespace App\Shared\Domain\Entity;

use DateTimeImmutable;

final class ProcessedMessage
{
    public const STATUS_PROCESSING = 'processing';
    public const STATUS_DONE = 'done';

    public function __construct(
        private string $id,
        private string $status,
        private DateTimeImmutable $expiresAt
    ) {
    }

    public function getId(): string
    {
        return $this->id;
    }

    public function getStatus(): string
    {
        return $this->status;
    }

    public function getExpiresAt(): DateTimeImmutable
    {
        return $this->expiresAt;
    }
}
