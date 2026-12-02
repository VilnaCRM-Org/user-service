<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Repository;

use App\User\Domain\Entity\AuthRefreshToken;
use App\User\Infrastructure\Repository\MongoDBAuthRefreshTokenRepository;
use App\User\Infrastructure\Repository\MongoDBWriteResultCounter;
use ArrayObject;
use DateTimeImmutable;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\ODM\MongoDB\DocumentManager;
use Doctrine\ODM\MongoDB\Query\Builder;
use Doctrine\ODM\MongoDB\Query\Query;
use PHPUnit\Framework\MockObject\MockObject;

final class MongoDBAuthRefreshTokenRepositoryTest extends MongoDBRepositoryTestCase
{
    private DocumentManager|MockObject $documentManager;
    private ManagerRegistry|MockObject $registry;
    private MongoDBWriteResultCounter $writeResultCounter;
    private MongoDBAuthRefreshTokenRepository $repository;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->documentManager = $this->createMock(DocumentManager::class);
        $this->registry = $this->createMock(ManagerRegistry::class);
        $this->registry
            ->expects($this->atLeastOnce())
            ->method('getManagerForClass')
            ->with(AuthRefreshToken::class)
            ->willReturn($this->documentManager);
        $this->writeResultCounter = new MongoDBWriteResultCounter();

        $this->repository = new MongoDBAuthRefreshTokenRepository(
            $this->documentManager,
            $this->registry,
            $this->writeResultCounter
        );
    }

    public function testSave(): void
    {
        $token = $this->createAuthRefreshToken();

        $this->documentManager->expects($this->once())
            ->method('persist')
            ->with($token);
        $this->documentManager->expects($this->once())
            ->method('flush');

        $this->repository->save($token);
    }

    public function testFindById(): void
    {
        $id = $this->faker->uuid();
        $expectedToken = $this->createAuthRefreshToken();
        $repositoryClass = MongoDBAuthRefreshTokenRepository::class;
        $repository = $this->getMockBuilder($repositoryClass)
            ->setConstructorArgs([
                $this->documentManager,
                $this->registry,
                $this->writeResultCounter,
            ])
            ->onlyMethods(['find'])
            ->getMock();

        $repository->expects($this->once())
            ->method('find')
            ->with($id)
            ->willReturn($expectedToken);

        $this->assertSame($expectedToken, $repository->findById($id));
    }

    public function testFindByTokenHash(): void
    {
        $tokenHash = $this->faker->sha256();
        $expectedToken = $this->createAuthRefreshToken();
        $repositoryClass = MongoDBAuthRefreshTokenRepository::class;
        $repository = $this->getMockBuilder($repositoryClass)
            ->setConstructorArgs([
                $this->documentManager,
                $this->registry,
                $this->writeResultCounter,
            ])
            ->onlyMethods(['findOneBy'])
            ->getMock();

        $repository->expects($this->once())
            ->method('findOneBy')
            ->with(['tokenHash' => $tokenHash])
            ->willReturn($expectedToken);

        $this->assertSame($expectedToken, $repository->findByTokenHash($tokenHash));
    }

    public function testFindByPlainToken(): void
    {
        $plainToken = $this->faker->sha256();
        $expectedToken = $this->createAuthRefreshToken();
        $repositoryClass = MongoDBAuthRefreshTokenRepository::class;
        $repository = $this->getMockBuilder($repositoryClass)
            ->setConstructorArgs([
                $this->documentManager,
                $this->registry,
                $this->writeResultCounter,
            ])
            ->onlyMethods(['findByTokenHash'])
            ->getMock();

        $repository->expects($this->once())
            ->method('findByTokenHash')
            ->with(hash('sha256', $plainToken))
            ->willReturn($expectedToken);

        $this->assertSame($expectedToken, $repository->findByPlainToken($plainToken));
    }

    public function testFindBySessionId(): void
    {
        $sessionId = $this->faker->uuid();
        $expectedTokens = [
            $this->createAuthRefreshToken(),
            $this->createAuthRefreshToken(),
        ];

        $repositoryClass = MongoDBAuthRefreshTokenRepository::class;
        $repository = $this->getMockBuilder($repositoryClass)
            ->setConstructorArgs([
                $this->documentManager,
                $this->registry,
                $this->writeResultCounter,
            ])
            ->onlyMethods(['findBy'])
            ->getMock();

        $repository->expects($this->once())
            ->method('findBy')
            ->with(['sessionId' => $sessionId])
            ->willReturn($expectedTokens);

        $this->assertSame($expectedTokens, $repository->findBySessionId($sessionId));
    }

    public function testDelete(): void
    {
        $token = $this->createAuthRefreshToken();

        $this->documentManager->expects($this->once())
            ->method('remove')
            ->with($token);
        $this->documentManager->expects($this->once())
            ->method('flush');

        $this->repository->delete($token);
    }

    public function testRevokeBySessionId(): void
    {
        $sessionId = $this->faker->uuid();
        $repository = $this->createRepositoryWithRevokeBySessionIdResult($sessionId, 2);

        $this->documentManager->expects($this->never())->method('persist');
        $this->documentManager->expects($this->never())->method('flush');
        $this->documentManager
            ->expects($this->once())
            ->method('clear')
            ->with(AuthRefreshToken::class);

        $repository->revokeBySessionId($sessionId);
    }

    public function testRevokeBySessionIdDoesNotClearWhenNothingWasModified(): void
    {
        $sessionId = $this->faker->uuid();
        $repository = $this->createRepositoryWithRevokeBySessionIdResult($sessionId, 0);

        $this->documentManager->expects($this->never())->method('clear');
        $repository->revokeBySessionId($sessionId);
    }

    public function testSupersedeActiveBySessionIdUpdatesActiveTokensAndClears(): void
    {
        $sessionId = $this->faker->uuid();
        $exceptTokenId = $this->faker->uuid();
        $supersededAt = new DateTimeImmutable();
        $recorded = $this->newSupersedeRecorder();
        $repository = $this->createRepositoryWithSupersedeResult($recorded, 1);

        $this->documentManager->expects($this->never())->method('persist');
        $this->documentManager->expects($this->never())->method('flush');
        $this->documentManager
            ->expects($this->once())
            ->method('clear')
            ->with(AuthRefreshToken::class);

        $repository->supersedeActiveBySessionId($sessionId, $exceptTokenId, $supersededAt);

        $this->assertSupersedeQueryShape($recorded, $sessionId, $exceptTokenId, $supersededAt);
    }

    public function testSupersedeActiveBySessionIdDoesNotClearWhenNothingWasModified(): void
    {
        $sessionId = $this->faker->uuid();
        $exceptTokenId = $this->faker->uuid();
        $supersededAt = new DateTimeImmutable();
        $recorded = $this->newSupersedeRecorder();
        $repository = $this->createRepositoryWithSupersedeResult($recorded, 0);

        $this->documentManager->expects($this->never())->method('clear');

        $repository->supersedeActiveBySessionId($sessionId, $exceptTokenId, $supersededAt);

        $this->assertSupersedeQueryShape($recorded, $sessionId, $exceptTokenId, $supersededAt);
    }

    public function testMarkAsRotatedIfActiveReturnsTrueWhenUpdateReturnsPositiveInt(): void
    {
        $repository = $this->createRepositoryWithUpdateResult(1);

        $this->assertTrue(
            $repository->markAsRotatedIfActive(
                $this->faker->sha256(),
                new DateTimeImmutable()
            )
        );
    }

    public function testMarkAsRotatedIfActiveReturnsFalseWhenUpdateReturnsZeroInt(): void
    {
        $repository = $this->createRepositoryWithUpdateResult(0);

        $this->assertFalse(
            $repository->markAsRotatedIfActive(
                $this->faker->sha256(),
                new DateTimeImmutable()
            )
        );
    }

    public function testMarkGraceUsedIfEligibleReturnsTrueWhenModifiedCountIsPositiveInt(): void
    {
        $repository = $this->createRepositoryWithUpdateResult(new WriteCountResult(1));

        $this->assertTrue(
            $repository->markGraceUsedIfEligible(
                $this->faker->sha256(),
                new DateTimeImmutable('-1 minute'),
                new DateTimeImmutable()
            )
        );
    }

    public function testMarkGraceUsedIfEligibleReturnsFalseWhenModifiedCountIsNotInt(): void
    {
        $repository = $this->createRepositoryWithUpdateResult(new WriteCountResult('1'));

        $this->assertFalse(
            $repository->markGraceUsedIfEligible(
                $this->faker->sha256(),
                new DateTimeImmutable('-1 minute'),
                new DateTimeImmutable()
            )
        );
    }

    public function testMarkAsRotatedIfActiveReturnsFalseWhenResultHasNoModifiedCountMethod(): void
    {
        $repository = $this->createRepositoryWithUpdateResult(new \stdClass());

        $this->assertFalse(
            $repository->markAsRotatedIfActive(
                $this->faker->sha256(),
                new DateTimeImmutable()
            )
        );
    }

    private function createAuthRefreshToken(): AuthRefreshToken
    {
        return new AuthRefreshToken(
            $this->faker->uuid(),
            $this->faker->uuid(),
            $this->faker->sha256(),
            new DateTimeImmutable('+1 month')
        );
    }

    private function createRepositoryWithUpdateResult(
        mixed $updateResult
    ): MongoDBAuthRefreshTokenRepository {
        $queryBuilder = $this->createMock(Builder::class);
        $query = $this->createMock(Query::class);
        $repository = $this->createRepositoryMockWithQueryBuilder(
            MongoDBAuthRefreshTokenRepository::class,
            [$this->documentManager, $this->registry, $this->writeResultCounter],
            $queryBuilder
        );

        $this->stubUpdateResultQuery($queryBuilder, $query, $updateResult);

        return $repository;
    }

    private function stubUpdateResultQuery(
        Builder $queryBuilder,
        Query $query,
        mixed $updateResult
    ): void {
        $queryBuilder->method('updateOne')->willReturnSelf();
        $queryBuilder->method('field')->willReturnSelf();
        $queryBuilder->method('equals')->willReturnSelf();
        $queryBuilder->method('gt')->willReturnSelf();
        $queryBuilder->method('gte')->willReturnSelf();
        $queryBuilder->method('set')->willReturnSelf();
        $queryBuilder->method('getQuery')->willReturn($query);

        $query->method('execute')->willReturn($updateResult);
    }

    private function createRepositoryWithRevokeBySessionIdResult(
        string $expectedSessionId,
        mixed $updateResult
    ): MongoDBAuthRefreshTokenRepository {
        $queryBuilder = $this->createMock(Builder::class);
        $query = $this->createMock(Query::class);
        $repository = $this->createRepositoryMockWithQueryBuilder(
            MongoDBAuthRefreshTokenRepository::class,
            [$this->documentManager, $this->registry, $this->writeResultCounter],
            $queryBuilder
        );

        $queryBuilder->expects($this->once())->method('updateMany')->willReturnSelf();
        $this->expectRevokeBySessionIdFields($queryBuilder, $expectedSessionId);
        $this->expectRevokeTimestampUpdate($queryBuilder);
        $this->expectQueryResult($queryBuilder, $query, $updateResult);

        return $repository;
    }

    private function expectRevokeBySessionIdFields(
        Builder $queryBuilder,
        string $expectedSessionId
    ): void {
        $queryBuilder
            ->expects($this->exactly(3))
            ->method('field')
            ->willReturnCallback(
                static function (string $field) use ($queryBuilder): Builder {
                    self::assertContains($field, ['sessionId', 'revokedAt']);

                    return $queryBuilder;
                }
            );
        $queryBuilder
            ->expects($this->exactly(2))
            ->method('equals')
            ->willReturnCallback(
                static function (mixed $value) use ($expectedSessionId, $queryBuilder): Builder {
                    self::assertContains($value, [$expectedSessionId, null]);

                    return $queryBuilder;
                }
            );
    }

    private function expectRevokeTimestampUpdate(Builder $queryBuilder): void
    {
        $queryBuilder
            ->expects($this->once())
            ->method('set')
            ->with($this->isInstanceOf(DateTimeImmutable::class))
            ->willReturnSelf();
    }

    private function expectQueryResult(Builder $queryBuilder, Query $query, mixed $result): void
    {
        $queryBuilder->expects($this->once())->method('getQuery')->willReturn($query);
        $query->expects($this->once())->method('execute')->willReturn($result);
    }

    private function createRepositoryWithSupersedeResult(
        ArrayObject $recorded,
        mixed $updateResult
    ): MongoDBAuthRefreshTokenRepository {
        $queryBuilder = $this->createMock(Builder::class);
        $query = $this->createMock(Query::class);
        $repository = $this->createRepositoryMockWithQueryBuilder(
            MongoDBAuthRefreshTokenRepository::class,
            [$this->documentManager, $this->registry, $this->writeResultCounter],
            $queryBuilder
        );

        $queryBuilder->expects($this->once())->method('updateMany')->willReturnSelf();
        $this->recordBuilderCalls($queryBuilder, $recorded, 6, 'field', 'fields');
        $this->recordBuilderCalls($queryBuilder, $recorded, 3, 'equals', 'equals');
        $this->recordBuilderCalls($queryBuilder, $recorded, 1, 'notEqual', 'notEqual');
        $this->recordBuilderCalls($queryBuilder, $recorded, 2, 'set', 'sets');
        $this->expectQueryResult($queryBuilder, $query, $updateResult);

        return $repository;
    }

    private function newSupersedeRecorder(): ArrayObject
    {
        return new ArrayObject(['fields' => [], 'equals' => [], 'notEqual' => [], 'sets' => []]);
    }

    private function recordBuilderCalls(
        Builder $queryBuilder,
        ArrayObject $recorded,
        int $times,
        string $method,
        string $key
    ): void {
        $queryBuilder->expects($this->exactly($times))->method($method)
            ->willReturnCallback(
                static function (mixed $value) use ($queryBuilder, $recorded, $key): Builder {
                    $recorded[$key] = [...$recorded[$key], $value];

                    return $queryBuilder;
                }
            );
    }

    private function assertSupersedeQueryShape(
        ArrayObject $recorded,
        string $expectedSessionId,
        string $exceptTokenId,
        DateTimeImmutable $supersededAt
    ): void {
        $this->assertSame(
            ['sessionId', 'rotatedAt', 'revokedAt', 'id', 'rotatedAt', 'graceUsed'],
            $recorded['fields']
        );
        $this->assertSame([$expectedSessionId, null, null], $recorded['equals']);
        $this->assertSame([$exceptTokenId], $recorded['notEqual']);
        $this->assertSame([$supersededAt, true], $recorded['sets']);
    }
}
