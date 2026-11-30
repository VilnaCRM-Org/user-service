<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

/**
 * Generates unguessable, server-side object keys. Clients never choose a key or a path.
 */
final class AvatarKeyFactory implements AvatarKeyFactoryInterface
{
    #[\Override]
    public function create(): string
    {
        return bin2hex(random_bytes(16)) . '.webp';
    }
}
