<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Repository;

use App\User\Domain\Entity\PasskeyCredential;
use App\User\Infrastructure\Repository\MongoDBPasskeyCredentialRepository;
use App\User\Infrastructure\Repository\MongoDBWriteResultCounter;
use DateTimeImmutable;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\ODM\MongoDB\DocumentManager;
use Doctrine\ODM\MongoDB\Query\Builder;
use Doctrine\ODM\MongoDB\Query\Query;
use PHPUnit\Framework\MockObject\MockObject;

final class MongoDBPasskeyCredentialUsageRepositoryTest extends MongoDBRepositoryTestCase
{
    private DocumentManager&MockObject $documentManager;
    private string $previousRecord;
    private string $newRecord;
    private PasskeyCredential $credential;
    private DateTimeImmutable $usedAt;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->documentManager = $this->createMock(DocumentManager::class);
        $this->previousRecord = json_encode(['counter' => 1], JSON_THROW_ON_ERROR);
        $this->newRecord = json_encode(['counter' => 2], JSON_THROW_ON_ERROR);
        $this->usedAt = new DateTimeImmutable();
        $this->credential = new PasskeyCredential(
            $this->faker->uuid(),
            $this->faker->uuid(),
            $this->faker->sha256(),
            $this->previousRecord,
            $this->faker->word(),
            new DateTimeImmutable()
        );
        $this->credential->markUsed($this->newRecord, $this->usedAt);
    }

    public function testRecordUsageUpdatesOnlyWhenStoredRecordIsUnchanged(): void
    {
        $repository = $this->createRepository(1);

        self::assertTrue($repository->recordUsage($this->credential, $this->previousRecord));
    }

    public function testRecordUsageReportsConflictWhenAnotherRequestAdvancedTheRecord(): void
    {
        $repository = $this->createRepository(0);

        self::assertFalse($repository->recordUsage($this->credential, $this->previousRecord));
    }

    private function createRepository(int $modifiedCount): MongoDBPasskeyCredentialRepository
    {
        $queryBuilder = $this->createMock(Builder::class);
        $query = $this->createMock(Query::class);
        $registry = $this->createMock(ManagerRegistry::class);
        $registry->method('getManagerForClass')->willReturn($this->documentManager);
        $repository = $this->createRepositoryMockWithQueryBuilder(
            MongoDBPasskeyCredentialRepository::class,
            [$this->documentManager, $registry, new MongoDBWriteResultCounter()],
            $queryBuilder
        );
        $this->stubConditionalUpdate($queryBuilder, $query, $modifiedCount);
        $this->documentManager->expects($this->once())->method('detach')->with($this->credential);
        $this->documentManager->expects($this->never())->method('flush');

        return $repository;
    }

    private function stubConditionalUpdate(
        Builder $queryBuilder,
        Query $query,
        int $modifiedCount
    ): void {
        $fields = [];
        $equals = [];
        $sets = [];
        $queryBuilder->expects($this->once())->method('updateOne')->willReturnSelf();
        $this->recordCalls($queryBuilder, 'field', $fields);
        $this->recordCalls($queryBuilder, 'equals', $equals);
        $this->recordCalls($queryBuilder, 'set', $sets);
        $queryBuilder->method('getQuery')->willReturn($query);
        $query->expects($this->once())->method('execute')->willReturnCallback(
            function () use (&$fields, &$equals, &$sets, $modifiedCount): int {
                $this->assertRecordedUpdate($fields, $equals, $sets);

                return $modifiedCount;
            }
        );
    }

    /**
     * @param list<DateTimeImmutable|string> $calls
     */
    private function recordCalls(Builder $queryBuilder, string $method, array &$calls): void
    {
        $queryBuilder->method($method)->willReturnCallback(
            static function (
                DateTimeImmutable|string $argument
            ) use (
                &$calls,
                $queryBuilder
            ): Builder {
                $calls[] = $argument;

                return $queryBuilder;
            }
        );
    }

    /**
     * @param list<DateTimeImmutable|string> $fields
     * @param list<DateTimeImmutable|string> $equals
     * @param list<DateTimeImmutable|string> $sets
     */
    private function assertRecordedUpdate(array $fields, array $equals, array $sets): void
    {
        self::assertSame(
            ['id', 'credentialRecord', 'credentialRecord', 'lastUsedAt'],
            $fields
        );
        self::assertSame([$this->credential->getId(), $this->previousRecord], $equals);
        self::assertSame([$this->newRecord, $this->usedAt], $sets);
    }
}
