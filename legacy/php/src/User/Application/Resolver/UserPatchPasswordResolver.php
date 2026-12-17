<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

final class UserPatchPasswordResolver
{
    public function resolve(?string $candidate, bool $provided): ?string
    {
        if (!$provided || $candidate === null) {
            return null;
        }

        return trim($candidate);
    }
}
