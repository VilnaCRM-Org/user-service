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
        $queryBuilder->method('field')->willReturnCallback(
            static function (string $name) use (&$fields, $queryBuilder): Builder {
                $fields[] = $name;

                return $queryBuilder;
            }
        );
        $queryBuilder->method('equals')->willReturnCallback(
            static function (mixed $value) use (&$equals, $queryBuilder): Builder {
                $equals[] = $value;

                return $queryBuilder;
            }
        );
        $queryBuilder->method('set')->willReturnCallback(
            static function (mixed $value) use (&$sets, $queryBuilder): Builder {
                $sets[] = $value;

                return $queryBuilder;
            }
        );
        $queryBuilder->method('getQuery')->willReturn($query);
        $query->expects($this->once())->method('execute')->willReturnCallback(
            function () use (&$fields, &$equals, &$sets, $modifiedCount): int {
                self::assertSame(
                    ['id', 'credentialRecord', 'credentialRecord', 'lastUsedAt'],
                    $fields
                );
                self::assertSame([$this->credential->getId(), $this->previousRecord], $equals);
                self::assertSame([$this->newRecord, $this->usedAt], $sets);

                return $modifiedCount;
            }
        );
    }
}
