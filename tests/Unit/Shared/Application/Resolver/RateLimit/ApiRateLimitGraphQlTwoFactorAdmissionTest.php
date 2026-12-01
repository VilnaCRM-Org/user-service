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
use Symfony\Component\RateLimiter\Storage\InMemoryStorage;

/**
 * The pending-session reads of completeTwoFactorUser may only happen after the request
 * consumed its twofa_verification_ip tokens (atomic admission, #550).
 */
final class ApiRateLimitGraphQlTwoFactorAdmissionTest extends ApiRateLimitGraphQlResolverTestCase
{
    private const IP_KEY = 'ip:203.0.113.7';

    /** @var array<string, RateLimiterFactory> */
    private array $factories = [];

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->factories = [
            'twofa_verification_ip' => $this->createLimiterFactory('twofa_verification_ip', 7),
            'twofa_verification_user' => $this->createLimiterFactory('twofa_verification_user', 5),
            'global_api_anonymous' => $this->createLimiterFactory('global_api_anonymous', 100),
        ];
    }

    public function testExhaustedIpBucketRejectsWithoutAnyRead(): void
    {
        $this->factories['twofa_verification_ip']->create(self::IP_KEY)->consume(7);
        $event = $this->handle($this->buildQuery(['s-1', 's-2']), $this->neverReadingRepository());

        self::assertSame(429, $event->getResponse()?->getStatusCode());
        self::assertSame(5, $this->remaining('twofa_verification_user', 'user:user-s-1'));
    }

    public function testMoreOccurrencesThanIpTokensRejectsWithoutAnyRead(): void
    {
        $ids = ['s-1', 's-2', 's-3', 's-4', 's-5', 's-6', 's-7', 's-8'];

        $event = $this->handle($this->buildQuery($ids), $this->neverReadingRepository());

        self::assertSame(429, $event->getResponse()?->getStatusCode());
        self::assertSame(0, $this->remaining('twofa_verification_ip', self::IP_KEY));
    }

    public function testEveryReadHappensAfterTheIpTokensWereConsumed(): void
    {
        $ipFactory = $this->factories['twofa_verification_ip'];
        $remainingAtRead = [];
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->method('findById')->willReturnCallback(
            static function (string $id) use ($ipFactory, &$remainingAtRead): PendingTwoFactor {
                $remainingAtRead[] = $ipFactory->create(self::IP_KEY)->consume(0)
                    ->getRemainingTokens();

                return new PendingTwoFactor($id, 'user-' . $id, new DateTimeImmutable());
            }
        );

        $this->handle($this->buildQuery(['s-1', 's-2', 's-3']), $repository);

        self::assertSame([4, 4, 4], $remainingAtRead);
    }

    public function testAdmittedRequestResolvesEveryUserTargetWithoutRefillRace(): void
    {
        $ids = ['s-1', 's-2', 's-3', 's-4', 's-5', 's-6', 's-7'];

        $event = $this->handle($this->buildQuery($ids), $this->createRepositoryResolving(7));

        self::assertNull($event->getResponse());
        self::assertSame(0, $this->remaining('twofa_verification_ip', self::IP_KEY));
        foreach ($ids as $id) {
            $userKey = 'user:user-' . $id;
            self::assertSame(4, $this->remaining('twofa_verification_user', $userKey));
        }
    }

    public function testExhaustedUserLimiterRejectsAfterTheIpTokensWereConsumed(): void
    {
        $this->factories['twofa_verification_user']->create('user:user-s-1')->consume(5);

        $event = $this->handle($this->buildQuery(['s-1']), $this->createRepositoryResolving(1));

        self::assertSame(429, $event->getResponse()?->getStatusCode());
        self::assertSame(6, $this->remaining('twofa_verification_ip', self::IP_KEY));
        self::assertSame(100, $this->remaining('global_api_anonymous', self::IP_KEY));
    }

    public function testGlobalLimiterIsConsumedOnceAfterBothPhases(): void
    {
        $this->handle($this->buildQuery(['s-1']), $this->createRepositoryResolving(1));

        self::assertSame(99, $this->remaining('global_api_anonymous', self::IP_KEY));
    }

    private function handle(
        string $query,
        PendingTwoFactorRepositoryInterface $repository
    ): RequestEvent {
        $event = new RequestEvent(
            $this->createMock(HttpKernelInterface::class),
            $this->createGraphQlRequest($query),
            HttpKernelInterface::MAIN_REQUEST
        );
        $listener = new ApiRateLimitListener(
            $this->factories,
            $this->createRequestResolver(null, $repository),
            $this->createMock(LoggerInterface::class),
        );
        $listener($event);

        return $event;
    }

    private function remaining(string $limiter, string $key): int
    {
        return $this->factories[$limiter]->create($key)->consume(0)->getRemainingTokens();
    }

    private function createLimiterFactory(string $id, int $limit): RateLimiterFactory
    {
        return new RateLimiterFactory(
            [
                'id' => $id,
                'policy' => 'token_bucket',
                'limit' => $limit,
                'rate' => ['interval' => '1 hour', 'amount' => $limit],
            ],
            new InMemoryStorage()
        );
    }

    private function neverReadingRepository(): PendingTwoFactorRepositoryInterface
    {
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->expects(self::never())->method('findById');

        return $repository;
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
