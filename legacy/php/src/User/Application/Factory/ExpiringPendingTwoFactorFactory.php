<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\User\Domain\Entity\PendingTwoFactor;
use App\User\Domain\Factory\PendingTwoFactorFactoryInterface;
use DateTimeImmutable;
use InvalidArgumentException;

final readonly class ExpiringPendingTwoFactorFactory
{
    private const DEFAULT_TTL_SECONDS = PendingTwoFactor::DEFAULT_TTL_MINUTES * 60;

    public function __construct(
        private PendingTwoFactorFactoryInterface $pendingTwoFactorFactory,
        private IdFactoryInterface $idFactory,
        private int $pendingTwoFactorTtlSeconds = self::DEFAULT_TTL_SECONDS,
    ) {
        if ($this->pendingTwoFactorTtlSeconds <= 0) {
            throw new InvalidArgumentException(
                'pendingTwoFactorTtlSeconds must be greater than 0.'
            );
        }
    }

    public function create(
        string $userId,
        DateTimeImmutable $createdAt,
        bool $rememberMe
    ): PendingTwoFactor {
        $pending = $this->pendingTwoFactorFactory->create(
            $this->idFactory->create(),
            $userId,
            $createdAt,
            $createdAt->modify(sprintf('+%d seconds', $this->pendingTwoFactorTtlSeconds))
        );

        return $rememberMe ? $pending->withRememberMe() : $pending;
    }
}
