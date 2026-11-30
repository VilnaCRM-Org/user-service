<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\User\Domain\Entity\PendingTwoFactor;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use DateTimeImmutable;

final class ApiRateLimitGraphQlPendingSessionTest extends ApiRateLimitGraphQlResolverTestCase
{
    public function testAliasesOfOneSessionLookItUpOnceButKeepEveryTarget(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::once())->method('findById')->with('s-1')->willReturn(
            new PendingTwoFactor('s-1', 'user-1', new DateTimeImmutable())
        );

        $request = $this->createGraphQlRequest($this->buildQuery(['s-1', 's-1', 's-1', 's-1']));

        $targets = $this->createGraphQlResolver(null, $repository)->resolve($request);

        self::assertCount(8, $targets);
        self::assertSame(4, $this->countTargets($targets, 'twofa_verification_ip'));
        self::assertSame(
            array_fill(0, 4, 'user:user-1'),
            $this->keysOf($targets, 'twofa_verification_user')
        );
    }

    public function testDistinctSessionsAreEachLookedUpOnce(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::exactly(3))->method('findById')->willReturnCallback(
            static fn (string $id): PendingTwoFactor => new PendingTwoFactor(
                $id,
                'user-' . $id,
                new DateTimeImmutable()
            )
        );

        $request = $this->createGraphQlRequest(
            $this->buildQuery(['s-1', 's-2', 's-1', 's-3', 's-2'])
        );

        $targets = $this->createGraphQlResolver(null, $repository)->resolve($request);

        self::assertSame(
            ['user:user-s-1', 'user:user-s-2', 'user:user-s-1', 'user:user-s-3', 'user:user-s-2'],
            $this->keysOf($targets, 'twofa_verification_user')
        );
    }

    public function testLookupsAreCappedButEveryInvocationKeepsItsIpTarget(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::exactly(5))->method('findById')->willReturnCallback(
            static fn (string $id): PendingTwoFactor => new PendingTwoFactor(
                $id,
                'user-' . $id,
                new DateTimeImmutable()
            )
        );

        $ids = ['s-1', 's-2', 's-3', 's-4', 's-5', 's-6', 's-7', 's-6', 's-1'];
        $targets = $this->createGraphQlResolver(null, $repository)
            ->resolve($this->createGraphQlRequest($this->buildQuery($ids)));

        self::assertSame(9, $this->countTargets($targets, 'twofa_verification_ip'));
        self::assertSame(
            ['user:user-s-1', 'user:user-s-2', 'user:user-s-3', 'user:user-s-4',
                'user:user-s-5', 'user:user-s-1'],
            $this->keysOf($targets, 'twofa_verification_user')
        );
    }

    public function testUnknownSessionIsLookedUpOnceAndOnlyThrottlesByIp(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::once())->method('findById')->with('missing')->willReturn(null);

        $request = $this->createGraphQlRequest(
            $this->buildQuery(['missing', 'missing', 'missing'])
        );

        $targets = $this->createGraphQlResolver(null, $repository)->resolve($request);

        self::assertCount(3, $targets);
        self::assertSame(3, $this->countTargets($targets, 'twofa_verification_ip'));
    }

    /**
     * @param list<string> $sessionIds
     */
    private function buildQuery(array $sessionIds): string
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
