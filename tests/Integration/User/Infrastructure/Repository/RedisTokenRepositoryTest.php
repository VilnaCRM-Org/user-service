<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Infrastructure\Repository;

use App\Tests\Integration\User\UserIntegrationTestCase;
use App\User\Domain\Entity\ConfirmationToken;
use App\User\Domain\Repository\TokenRepositoryInterface;
use Psr\Cache\CacheItemPoolInterface;

final class RedisTokenRepositoryTest extends UserIntegrationTestCase
{
    private TokenRepositoryInterface $tokenRepository;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->tokenRepository = $this->container->get(
            TokenRepositoryInterface::class
        );
    }

    public function testSaveAndFind(): void
    {
        $tokenValue = $this->faker->uuid();
        $userId = $this->faker->uuid();
        $token = $this->issueToken($tokenValue, $userId);

        $this->tokenRepository->save($token);

        $foundToken = $this->tokenRepository->find($tokenValue);

        $this->assertInstanceOf(ConfirmationToken::class, $foundToken);
        $this->assertSame(hash('sha256', $tokenValue), $foundToken->getTokenValue());
        $this->assertEquals($userId, $foundToken->getUserID());
    }

    public function testRawTokenIsNeverStoredInRedis(): void
    {
        $tokenValue = $this->faker->sha256();
        $userId = $this->faker->uuid();
        $token = $this->issueToken($tokenValue, $userId);

        $this->tokenRepository->save($token);

        $cache = $this->container->get('cache.app');
        $this->assertInstanceOf(CacheItemPoolInterface::class, $cache);
        $rawKeyExists = $cache->hasItem('token-tokenValue-' . $tokenValue);
        $byDigest = $cache->getItem('token-tokenValue-' . $token->getTokenValue())->get();
        $byUser = $cache->getItem('token-userID-' . $userId)->get();
        $this->tokenRepository->delete($token);

        $this->assertFalse($rawKeyExists);
        $this->assertIsString($byDigest);
        $this->assertStringNotContainsString($tokenValue, $byDigest);
        $this->assertSame($byDigest, $byUser);
    }

    public function testFindByUserId(): void
    {
        $tokenValue = $this->faker->uuid();
        $userId = $this->faker->uuid();
        $token = $this->issueToken($tokenValue, $userId);

        $this->tokenRepository->save($token);

        $foundToken = $this->tokenRepository->findByUserId($userId);

        $this->assertInstanceOf(ConfirmationToken::class, $foundToken);
        $this->assertSame(hash('sha256', $tokenValue), $foundToken->getTokenValue());
        $this->assertEquals($userId, $foundToken->getUserID());
    }

    public function testDelete(): void
    {
        $tokenValue = $this->faker->uuid();
        $userId = $this->faker->uuid();
        $token = $this->issueToken($tokenValue, $userId);

        $this->tokenRepository->save($token);

        $this->tokenRepository->delete($token);

        $foundToken = $this->tokenRepository->find($tokenValue);
        $this->assertNull($foundToken);

        $foundTokenByUserId = $this->tokenRepository->findByUserId($userId);
        $this->assertNull($foundTokenByUserId);
    }

    public function testTokenRateLimitingSurvivesSerialization(): void
    {
        $tokenValue = $this->faker->uuid();
        $userId = $this->faker->uuid();
        $token = $this->issueToken($tokenValue, $userId);

        $token->send();

        $this->tokenRepository->save($token);

        $foundToken = $this->tokenRepository->findByUserId($userId);

        $this->assertInstanceOf(ConfirmationToken::class, $foundToken);
        $this->assertSame(1, $foundToken->getTimesSent());

        $this->expectException(\App\User\Domain\Exception\UserTimedOutException::class);
        $foundToken->send();
    }

    private function issueToken(string $plainToken, string $userId): ConfirmationToken
    {
        return new ConfirmationToken(hash('sha256', $plainToken), $userId, $plainToken);
    }
}
