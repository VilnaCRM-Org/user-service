<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\EventListener\ApiRateLimitListener;
use App\User\Domain\Entity\PendingTwoFactor;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use DateTimeImmutable;
use Psr\Log\LoggerInterface;
use Symfony\Component\HttpKernel\Event\RequestEvent;
use Symfony\Component\HttpKernel\HttpKernelInterface;
use Symfony\Component\RateLimiter\RateLimiterFactory;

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

    public function testConfiguredIpLimitSetsHowManyDistinctSessionsAreLookedUp(): void
    {
        $repository = $this->createRepositoryResolvingEverySession(7);
        $ids = ['s-1', 's-2', 's-3', 's-4', 's-5', 's-6', 's-7'];

        $targets = $this->createGraphQlResolver(null, $repository, $this->createIpLimiterFactory(7))
            ->resolve($this->createGraphQlRequest($this->buildQuery($ids)));

        self::assertSame(7, $this->countTargets($targets, 'twofa_verification_ip'));
        self::assertSame(
            array_map(static fn (string $id): string => 'user:user-' . $id, $ids),
            $this->keysOf($targets, 'twofa_verification_user')
        );
    }

    public function testRequestBeyondTheIpBudgetReadsNothingAndKeepsEveryIpTarget(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::never())->method('findById');

        $ids = ['s-1', 's-2', 's-3', 's-4', 's-5', 's-6'];
        $targets = $this->createGraphQlResolver(null, $repository, $this->createIpLimiterFactory(5))
            ->resolve($this->createGraphQlRequest($this->buildQuery($ids)));

        self::assertSame(6, $this->countTargets($targets, 'twofa_verification_ip'));
        self::assertSame([], $this->keysOf($targets, 'twofa_verification_user'));
    }

    public function testAliasesOfOneSessionCountAgainstTheIpBudget(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::never())->method('findById');

        $targets = $this->createGraphQlResolver(null, $repository, $this->createIpLimiterFactory(2))
            ->resolve($this->createGraphQlRequest($this->buildQuery(['s-1', 's-1', 's-1'])));

        self::assertSame(3, $this->countTargets($targets, 'twofa_verification_ip'));
        self::assertSame([], $this->keysOf($targets, 'twofa_verification_user'));
    }

    public function testExhaustedIpBudgetReadsNothing(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::never())->method('findById');
        $factory = $this->createIpLimiterFactory(3);
        $factory->create('ip:203.0.113.7')->consume(3);

        $targets = $this->createGraphQlResolver(null, $repository, $factory)
            ->resolve($this->createGraphQlRequest($this->buildQuery(['s-1'])));

        self::assertSame(1, $this->countTargets($targets, 'twofa_verification_ip'));
        self::assertSame([], $this->keysOf($targets, 'twofa_verification_user'));
    }

    public function testNoLimiterPeekWithoutPendingSessionsOrRepository(): void
    {
        $never = $this->createMock(RateLimiterFactory::class);
        $never->expects(self::never())->method('create');
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);

        $signIn = $this->createGraphQlRequest(
            'mutation { signInUser(input: {email: "a@b.co"}) { user { id } } }'
        );
        $this->createGraphQlResolver(null, $repository, $never)->resolve($signIn);

        $twoFactor = $this->createGraphQlRequest($this->buildQuery(['s-1']));
        $targets = $this->createGraphQlResolver(null, null, $never)->resolve($twoFactor);

        self::assertSame(1, $this->countTargets($targets, 'twofa_verification_ip'));
    }

    public function testListenerRejectsAnExhaustedIpWithoutAnyPendingSessionRead(): void
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::never())->method('findById');
        $factory = $this->createIpLimiterFactory(3);
        $factory->create('ip:203.0.113.7')->consume(3);
        $never = $this->createMock(RateLimiterFactory::class);
        $never->expects(self::never())->method('create');

        $event = new RequestEvent(
            $this->createMock(HttpKernelInterface::class),
            $this->createGraphQlRequest($this->buildQuery(['s-1', 's-2'])),
            HttpKernelInterface::MAIN_REQUEST
        );
        $this->createListener($factory, $never, $repository)($event);

        self::assertSame(429, $event->getResponse()?->getStatusCode());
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

    private function createListener(
        RateLimiterFactory $ipFactory,
        RateLimiterFactory $unusedFactory,
        PendingTwoFactorRepositoryInterface $repository
    ): ApiRateLimitListener {
        return new ApiRateLimitListener(
            [
                'twofa_verification_ip' => $ipFactory,
                'twofa_verification_user' => $unusedFactory,
                'global_api_anonymous' => $unusedFactory,
            ],
            $this->createRequestResolver(null, $repository, $ipFactory),
            $this->createMock(LoggerInterface::class),
        );
    }

    private function createRepositoryResolvingEverySession(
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
