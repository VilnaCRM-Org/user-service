<?php

declare(strict_types=1);

namespace App\Shared\Domain\Entity;

use DateTimeImmutable;

final class ProcessedMessage
{
    public function __construct(
        private string $id,
        private DateTimeImmutable $processedAt,
        private DateTimeImmutable $expiresAt
    ) {
    }

    public function getId(): string
    {
        return $this->id;
    }

    public function getProcessedAt(): DateTimeImmutable
    {
        return $this->processedAt;
    }

    public function getExpiresAt(): DateTimeImmutable
    {
        return $this->expiresAt;
    }
}
