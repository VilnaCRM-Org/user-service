<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

/**
 * Generates unguessable, server-side object keys. Clients never choose a key or a path.
 */
final class AvatarKeyFactory implements AvatarKeyFactoryInterface
{
    public const PATTERN = '[a-f0-9]{32}\.webp';

    #[\Override]
    public function create(): string
    {
        return bin2hex(random_bytes(16)) . '.webp';
    }
}
