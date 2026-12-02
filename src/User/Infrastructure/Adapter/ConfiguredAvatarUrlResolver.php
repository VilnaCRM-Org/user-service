<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Adapter;

use App\User\Domain\Contract\AvatarUrlResolverInterface;
use App\User\Infrastructure\Factory\AvatarStorageFactory;

/**
 * Appends the key to the configured public origin: the CDN in front of the bucket (S3 driver,
 * where the object key prefix is part of the URL path) or this service's own `/api/avatars`
 * route (local driver, which has no prefix).
 */
final readonly class ConfiguredAvatarUrlResolver implements AvatarUrlResolverInterface
{
    private string $keyPrefix;

    public function __construct(
        private string $publicBaseUrl,
        string $driver = AvatarStorageFactory::DRIVER_LOCAL,
        string $s3Prefix = ''
    ) {
        $trimmed = trim($s3Prefix, '/');
        $this->keyPrefix = $driver === AvatarStorageFactory::DRIVER_S3 && $trimmed !== ''
            ? $trimmed . '/'
            : '';
    }

    #[\Override]
    public function resolve(string $key): string
    {
        return rtrim($this->publicBaseUrl, '/') . '/' . $this->keyPrefix . $key;
    }
}
