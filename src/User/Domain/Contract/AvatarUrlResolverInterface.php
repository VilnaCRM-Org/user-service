<?php

declare(strict_types=1);

namespace App\User\Domain\Contract;

interface AvatarUrlResolverInterface
{
    /**
     * Builds the public URL (CDN or service origin) for a stored avatar key.
     */
    public function resolve(string $key): string;
}
