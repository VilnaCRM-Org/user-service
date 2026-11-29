<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Factory;

use App\User\Domain\Contract\AvatarStorageInterface;
use InvalidArgumentException;
use Symfony\Contracts\Service\ServiceProviderInterface;

/**
 * Picks the avatar storage adapter named by AVATAR_STORAGE_DRIVER (`s3` or `local`). Adapters are
 * resolved lazily from a service locator, so the unused one is never built.
 */
final readonly class AvatarStorageFactory
{
    public const DRIVER_S3 = 's3';
    public const DRIVER_LOCAL = 'local';

    /**
     * @param ServiceProviderInterface<AvatarStorageInterface> $adapters
     */
    public function __construct(
        private string $driver,
        private ServiceProviderInterface $adapters
    ) {
    }

    public function create(): AvatarStorageInterface
    {
        if (!in_array($this->driver, [self::DRIVER_S3, self::DRIVER_LOCAL], true)) {
            throw new InvalidArgumentException(
                sprintf('Unsupported AVATAR_STORAGE_DRIVER "%s" (s3 or local).', $this->driver)
            );
        }

        return $this->adapters->get($this->driver);
    }
}
