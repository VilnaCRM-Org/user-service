<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Observability\Processor;

/**
 * Chooses the key under which a redacted entry is stored: a scrubbed key that is already taken
 * gets `#2`, `#3`, ... appended, so entries whose keys scrub to the same text never overwrite
 * each other. The text of an integer key is its own scrubbed form, so it is never changed.
 */
final class KeyDeduplicator
{
    /**
     * @param array<int|string, array|object|scalar|null> $taken
     */
    public function unique(string $scrubbed, array $taken): string
    {
        $candidate = $scrubbed;
        $suffix = 2;
        while (array_key_exists($candidate, $taken)) {
            $candidate = $scrubbed . '#' . $suffix;
            ++$suffix;
        }

        return $candidate;
    }
}
