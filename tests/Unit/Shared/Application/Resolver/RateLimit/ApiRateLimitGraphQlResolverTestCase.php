<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

/**
 * Groups the GraphQL resolver tests under one parent, so that the shared rate-limit
 * test case keeps a balanced class hierarchy.
 */
abstract class ApiRateLimitGraphQlResolverTestCase extends RateLimitClientTestCase
{
    /**
     * @param list<array{name: string, key: string}> $targets
     *
     * @return list<string>
     */
    protected function keysOf(array $targets, string $name): array
    {
        $keys = [];
        foreach ($targets as $target) {
            if ($target['name'] === $name) {
                $keys[] = $target['key'];
            }
        }

        return $keys;
    }

    /**
     * @param list<array{name: string, key: string}> $targets
     */
    protected function countTargets(array $targets, string $name): int
    {
        return count($this->keysOf($targets, $name));
    }
}
