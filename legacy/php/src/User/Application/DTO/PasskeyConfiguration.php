<?php

declare(strict_types=1);

namespace App\User\Application\DTO;

use DateTimeImmutable;

use function sprintf;

/**
 * Normalized passkey settings; PasskeyConfigurationFactory validates the raw values.
 */
final readonly class PasskeyConfiguration
{
    /**
     * @param list<string> $allowedOrigins
     */
    public function __construct(
        private string $rpId,
        private string $rpName,
        private array $allowedOrigins,
        private int $timeoutSeconds,
        private int $challengeTtlSeconds
    ) {
    }

    public function getRpId(): string
    {
        return $this->rpId;
    }

    public function getRpName(): string
    {
        return $this->rpName;
    }

    /**
     * @return list<string>
     */
    public function getAllowedOrigins(): array
    {
        return $this->allowedOrigins;
    }

    public function getTimeoutMilliseconds(): int
    {
        return $this->timeoutSeconds * 1000;
    }

    public function challengeExpiresAt(DateTimeImmutable $createdAt): DateTimeImmutable
    {
        return $createdAt->modify(sprintf('+%d seconds', $this->challengeTtlSeconds));
    }
}
