<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Factory;

use App\User\Domain\Contract\AvatarStorageInterface;
use InvalidArgumentException;

/**
 * Picks the avatar storage adapter named by AVATAR_STORAGE_DRIVER (`s3` or `local`).
 */
final readonly class AvatarStorageFactory
{
    public const DRIVER_S3 = 's3';
    public const DRIVER_LOCAL = 'local';

    public function __construct(
        private string $driver,
        private AvatarStorageInterface $s3,
        private AvatarStorageInterface $local
    ) {
    }

    public function create(): AvatarStorageInterface
    {
        return match ($this->driver) {
            self::DRIVER_S3 => $this->s3,
            self::DRIVER_LOCAL => $this->local,
            default => throw new InvalidArgumentException(
                sprintf('Unsupported AVATAR_STORAGE_DRIVER "%s" (s3 or local).', $this->driver)
            ),
        };
    }
}
