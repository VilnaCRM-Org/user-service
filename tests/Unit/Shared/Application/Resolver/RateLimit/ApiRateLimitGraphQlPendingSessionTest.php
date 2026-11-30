<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\User\Domain\Entity\PendingTwoFactor;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use DateTimeImmutable;
use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitGraphQlPendingSessionTest extends ApiRateLimitGraphQlResolverTestCase
{
    public function testImmediatePhaseNeverReadsPendingSessions(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::never())->method('findById');

        $request = $this->createGraphQlRequest($this->buildQuery(['s-1', 's-2', 's-1']));

        $targets = $this->createGraphQlResolver(null, $repository)->resolve($request);

        self::assertCount(3, $targets);
        self::assertSame(3, $this->countTargets($targets, 'twofa_verification_ip'));
        self::assertSame(
            ['ip:203.0.113.7', 'ip:203.0.113.7', 'ip:203.0.113.7'],
            $this->keysOf($targets, 'twofa_verification_ip')
        );
    }

    public function testAliasesOfOneSessionAreReadOnceButKeepEveryDeferredTarget(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::once())->method('findById')->with('s-1')->willReturn(
            new PendingTwoFactor('s-1', 'user-1', new DateTimeImmutable())
        );

        $request = $this->createGraphQlRequest($this->buildQuery(['s-1', 's-1', 's-1', 's-1']));

        $targets = $this->createGraphQlResolver(null, $repository)->resolveDeferred($request);

        self::assertSame(
            array_fill(0, 4, ['name' => 'twofa_verification_user', 'key' => 'user:user-1']),
            $targets
        );
    }

    public function testDistinctSessionsAreEachReadOnceInOccurrenceOrder(): void
    {
        $request = $this->createGraphQlRequest(
            $this->buildQuery(['s-1', 's-2', 's-1', 's-3', 's-2'])
        );

        $targets = $this->createGraphQlResolver(null, $this->createRepositoryResolving(3))
            ->resolveDeferred($request);

        self::assertSame(
            ['user:user-s-1', 'user:user-s-2', 'user:user-s-1', 'user:user-s-3', 'user:user-s-2'],
            $this->keysOf($targets, 'twofa_verification_user')
        );
    }

    public function testUnknownSessionIsReadOnceAndHasNoDeferredTarget(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::once())->method('findById')->with('missing')->willReturn(null);

        $request = $this->createGraphQlRequest(
            $this->buildQuery(['missing', 'missing', 'missing'])
        );

        self::assertSame(
            [],
            $this->createGraphQlResolver(null, $repository)->resolveDeferred($request)
        );
    }

    public function testNothingIsReadWithoutPendingSessionsOrOutsideGraphQl(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::never())->method('findById');
        $resolver = $this->createGraphQlResolver(null, $repository);

        $signIn = $this->createGraphQlRequest(
            'mutation { signInUser(input: {email: "a@b.co"}) { user { id } } }'
        );
        $noSession = $this->createGraphQlRequest(
            'mutation { completeTwoFactorUser(input: {twoFactorCode: "1"}) { user { id } } }'
        );
        $rest = Request::create(
            '/api/signin/2fa',
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/json'],
            '{"pending_session_id":"s-1"}'
        );

        self::assertSame([], $resolver->resolveDeferred($signIn));
        self::assertSame([], $resolver->resolveDeferred($noSession));
        self::assertSame([], $resolver->resolveDeferred($rest));
    }

    public function testWithoutRepositoryThereIsNoDeferredTarget(): void
    {
        $request = $this->createGraphQlRequest($this->buildQuery(['s-1']));

        self::assertSame([], $this->createGraphQlResolver(null, null)->resolveDeferred($request));
    }

    private function createRepositoryResolving(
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
