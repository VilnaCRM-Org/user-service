<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Infrastructure;

use App\Tests\Integration\IntegrationTestCase;
use App\User\Application\Provider\AccountLockoutProviderInterface;
use Redis;

final class AccountLockoutProviderIntegrationTest extends IntegrationTestCase
{
    private AccountLockoutProviderInterface $lockout;
    private Redis $redis;
    private string $email;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->lockout = $this->container->get('test.account_lockout_provider');
        $this->redis = $this->container->get('test.account_lockout_redis');
        $this->email = strtolower($this->faker->unique()->safeEmail());
    }

    #[\Override]
    protected function tearDown(): void
    {
        $this->lockout->clearFailures($this->email);

        parent::tearDown();
    }

    public function testTwentiethFailureLocksAccount(): void
    {
        $this->recordFailures(AccountLockoutProviderInterface::MAX_ATTEMPTS - 1);
        $this->assertFalse($this->lockout->isLocked($this->email));

        $this->assertTrue($this->lockout->recordFailure($this->email));
        $this->assertTrue($this->lockout->isLocked($this->email));
    }

    public function testFailuresWhileLockedDoNotExtendLock(): void
    {
        $this->recordFailures(AccountLockoutProviderInterface::MAX_ATTEMPTS);
        $this->redis->expire($this->lockKey(), 30);

        $this->recordFailures(AccountLockoutProviderInterface::MAX_ATTEMPTS);

        $ttl = $this->redis->ttl($this->lockKey());
        $this->assertGreaterThan(0, $ttl);
        $this->assertLessThanOrEqual(30, $ttl);
    }

    public function testFailuresWhileLockedAreNotCounted(): void
    {
        $this->recordFailures(AccountLockoutProviderInterface::MAX_ATTEMPTS);

        $this->assertTrue($this->lockout->recordFailure($this->email));
        $this->assertSame(0, $this->redis->exists($this->attemptsKey()));
    }

    public function testExpiredLockNeedsFullRunOfFailuresToRelock(): void
    {
        $this->recordFailures(AccountLockoutProviderInterface::MAX_ATTEMPTS);
        $this->redis->del($this->lockKey());

        $this->assertFalse($this->lockout->recordFailure($this->email));
        $this->recordFailures(AccountLockoutProviderInterface::MAX_ATTEMPTS - 2);
        $this->assertFalse($this->lockout->isLocked($this->email));
        $this->assertTrue($this->lockout->recordFailure($this->email));
    }

    private function recordFailures(int $count): void
    {
        for ($attempt = 0; $attempt < $count; ++$attempt) {
            $this->lockout->recordFailure($this->email);
        }
    }

    private function attemptsKey(): string
    {
        return sprintf('signin_lockout_%s', hash('sha256', $this->email));
    }

    private function lockKey(): string
    {
        return sprintf('signin_lock_%s', hash('sha256', $this->email));
    }
}
