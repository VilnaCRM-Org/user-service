<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlResolver;
use App\User\Domain\Entity\PendingTwoFactor;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use DateTimeImmutable;
use Symfony\Component\HttpFoundation\Request;

/**
 * Groups the GraphQL resolver tests under one parent, so that the shared rate-limit
 * test case keeps a balanced class hierarchy.
 */
abstract class ApiRateLimitGraphQlResolverTestCase extends RateLimitClientTestCase
{
    /**
     * @return list<array{name: string, key: string}> immediate targets, then deferred ones
     */
    protected function resolveBothPhases(
        ApiRateLimitGraphQlResolver $resolver,
        Request $request
    ): array {
        return array_merge($resolver->resolve($request), $resolver->resolveDeferred($request));
    }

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

    protected function createRepositoryResolving(
        int $expectedReads
    ): PendingTwoFactorRepositoryInterface {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::exactly($expectedReads))->method('findById')
            ->willReturnCallback(
                static fn (string $id): PendingTwoFactor => new PendingTwoFactor(
                    $id,
                    'user-' . $id,
                    new DateTimeImmutable()
                )
            );

        return $repository;
    }

    /**
     * @param list<string> $sessionIds
     */
    protected function buildQuery(array $sessionIds): string
    {
        $fields = [];
        foreach ($sessionIds as $index => $sessionId) {
            $fields[] = sprintf(
                'a%d: completeTwoFactorUser(input: {pendingSessionId: "%s"}) { user { id } }',
                $index,
                $sessionId
            );
        }

        return 'mutation { ' . implode(' ', $fields) . ' }';
    }
}
