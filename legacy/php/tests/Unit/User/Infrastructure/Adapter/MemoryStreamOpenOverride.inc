<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Adapter;

final class MemoryStreamOpenTestDouble
{
    private static bool $forceFailure = false;

    public static function enableFailure(): void
    {
        self::$forceFailure = true;
    }

    public static function disableFailure(): void
    {
        self::$forceFailure = false;
    }

    public static function isFailureEnabled(): bool
    {
        return self::$forceFailure;
    }
}

/**
 * @return resource|false
 */
function fopen(string $filename, string $mode)
{
    if (MemoryStreamOpenTestDouble::isFailureEnabled()) {
        return false;
    }

    return \fopen($filename, $mode);
}
