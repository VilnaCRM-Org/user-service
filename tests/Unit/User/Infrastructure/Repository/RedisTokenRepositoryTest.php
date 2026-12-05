<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Repository;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\ConfirmationToken;
use App\User\Domain\Factory\ConfirmationTokenFactory;
use App\User\Infrastructure\Repository\RedisTokenRepository;
use Symfony\Component\Cache\Adapter\ArrayAdapter;
use Symfony\Component\Clock\MockClock;
use Symfony\Component\Serializer\Encoder\JsonEncoder;
use Symfony\Component\Serializer\Serializer;

final class RedisTokenRepositoryTest extends UnitTestCase
{
    private ArrayAdapter $cache;
    private MockClock $clock;
    private RedisTokenRepository $repository;
    private ConfirmationTokenFactory $tokenFactory;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->clock = new MockClock();
        $this->cache = new ArrayAdapter(0, true, 0, 0, $this->clock);
        $this->repository = new RedisTokenRepository(
            $this->cache,
            new Serializer([], [new JsonEncoder()])
        );
        $this->tokenFactory = new ConfirmationTokenFactory(
            $this->faker->numberBetween(8, 16)
        );
    }

    public function testSaveWritesOnlyKeysBuiltFromTheDigest(): void
    {
        $userId = $this->faker->uuid();
        $token = $this->tokenFactory->create($userId);
        $digest = hash('sha256', $token->getPlainToken());

        $this->repository->save($token);

        $this->assertSame(
            ['token-tokenValue-' . $digest, 'token-userID-' . $userId],
            $this->storedKeys()
        );
    }

    public function testSaveNeverPersistsTheRawTokenInKeysOrValues(): void
    {
        $token = $this->tokenFactory->create($this->faker->uuid());

        $this->repository->save($token);

        $this->assertStringNotContainsString(
            $token->getPlainToken(),
            (string) json_encode($this->cache->getValues())
        );
    }

    public function testSaveStoresOnlyTheWhitelistedFieldsWithTheDigest(): void
    {
        $userId = $this->faker->uuid();
        $token = $this->tokenFactory->createFromPlainToken(
            $this->faker->sha256(),
            $userId
        );
        $token->setTimesSent(2);

        $this->repository->save($token);

        $this->assertSame([
            'tokenValue' => $token->getTokenValue(),
            'userID' => $userId,
            'timesSent' => 2,
            'allowedToSendAfter' => $token->getAllowedToSendAfter()->format(DATE_ATOM),
        ], $this->storedDocument('token-userID-' . $userId));
    }

    public function testFindHashesTheRawToken(): void
    {
        $userId = $this->faker->uuid();
        $token = $this->tokenFactory->create($userId);
        $this->repository->save($token);

        $found = $this->repository->find($token->getPlainToken());

        $this->assertInstanceOf(ConfirmationToken::class, $found);
        $this->assertSame($token->getTokenValue(), $found->getTokenValue());
        $this->assertSame($userId, $found->getUserID());
        $this->assertNull($found->getPlainToken());
    }

    public function testFindDoesNotAcceptTheStoredDigestOrOtherValues(): void
    {
        $token = $this->tokenFactory->create($this->faker->uuid());
        $this->repository->save($token);

        $this->assertNull($this->repository->find($token->getTokenValue()));
        $this->assertNull($this->repository->find($this->faker->sha256()));
    }

    public function testFindByHashUsesTheDigestAsIs(): void
    {
        $token = $this->tokenFactory->create($this->faker->uuid());
        $this->repository->save($token);

        $found = $this->repository->findByHash($token->getTokenValue());

        $this->assertInstanceOf(ConfirmationToken::class, $found);
        $this->assertSame($token->getTokenValue(), $found->getTokenValue());
        $this->assertNull($this->repository->findByHash($token->getPlainToken()));
    }

    public function testFindByUserIdKeepsTheThrottlingState(): void
    {
        $userId = $this->faker->uuid();
        $token = $this->tokenFactory->create($userId);
        $token->send();
        $this->repository->save($token);

        $found = $this->repository->findByUserId($userId);

        $this->assertInstanceOf(ConfirmationToken::class, $found);
        $this->assertSame(1, $found->getTimesSent());
        $this->assertSame(
            $token->getAllowedToSendAfter()->format(DATE_ATOM),
            $found->getAllowedToSendAfter()->format(DATE_ATOM)
        );
        $this->assertNull($this->repository->findByUserId($this->faker->uuid()));
    }

    public function testDeleteRemovesBothKeys(): void
    {
        $token = $this->tokenFactory->create($this->faker->uuid());
        $this->repository->save($token);

        $this->repository->delete($token);

        $this->assertSame([], $this->storedKeys());
    }

    public function testSavingARotatedTokenInvalidatesThePreviousOne(): void
    {
        $userId = $this->faker->uuid();
        $previous = $this->tokenFactory->create($userId);
        $this->repository->save($previous);
        $rotated = $this->tokenFactory->rotate($previous);

        $this->repository->save($rotated);

        $this->assertSame(
            ['token-tokenValue-' . $rotated->getTokenValue(), 'token-userID-' . $userId],
            $this->storedKeys()
        );
        $this->assertNull($this->repository->find($previous->getPlainToken()));
        $this->assertNotNull($this->repository->find($rotated->getPlainToken()));
    }

    public function testFindRejectsADigestThatIsNoLongerTheUsersToken(): void
    {
        $userId = $this->faker->uuid();
        $stale = $this->tokenFactory->create($userId);
        $this->repository->save($stale);
        $staleKey = 'token-tokenValue-' . $stale->getTokenValue();
        $staleDocument = $this->cache->getItem($staleKey)->get();
        $current = $this->tokenFactory->rotate($stale);
        $this->repository->save($current);

        $this->cache->save($this->cache->getItem($staleKey)->set($staleDocument));

        $this->assertNull($this->repository->find($stale->getPlainToken()));
        $this->assertNotNull($this->repository->find($current->getPlainToken()));
    }

    public function testFindRejectsADigestWhoseUserHasNoCurrentToken(): void
    {
        $token = $this->tokenFactory->create($this->faker->uuid());
        $this->repository->save($token);

        $this->cache->deleteItem('token-userID-' . $token->getUserID());

        $this->assertNull($this->repository->find($token->getPlainToken()));
    }

    public function testSavingTheSameTokenAgainKeepsItAvailable(): void
    {
        $token = $this->tokenFactory->create($this->faker->uuid());
        $this->repository->save($token);

        $this->repository->save($token);

        $this->assertCount(2, $this->storedKeys());
        $this->assertNotNull($this->repository->find($token->getPlainToken()));
    }

    public function testTokensExpireAfterTwentyFourHours(): void
    {
        $token = $this->tokenFactory->create($this->faker->uuid());
        $this->repository->save($token);

        $this->clock->sleep(86399);
        $this->assertNotNull($this->repository->find($token->getPlainToken()));

        $this->clock->sleep(2);
        $this->assertNull($this->repository->find($token->getPlainToken()));
    }

    /**
     * @return array<int, string>
     */
    private function storedKeys(): array
    {
        $keys = array_keys($this->cache->getValues());
        sort($keys);

        return $keys;
    }

    /**
     * @return array<string, int|string>
     */
    private function storedDocument(string $key): array
    {
        $document = $this->cache->getItem($key)->get();

        return json_decode($document, true, 512, JSON_THROW_ON_ERROR);
    }
}
