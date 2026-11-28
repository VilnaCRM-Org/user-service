<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Adapter;

use App\User\Domain\Contract\AvatarUrlResolverInterface;

/**
 * Appends the key to the configured public origin: the CDN / ingress path that fronts the
 * storage, or this service's own `/api/avatars` route.
 */
final readonly class ConfiguredAvatarUrlResolver implements AvatarUrlResolverInterface
{
    public function __construct(private string $publicBaseUrl)
    {
    }

    #[\Override]
    public function resolve(string $key): string
    {
        return rtrim($this->publicBaseUrl, '/') . '/' . $key;
    }
}
