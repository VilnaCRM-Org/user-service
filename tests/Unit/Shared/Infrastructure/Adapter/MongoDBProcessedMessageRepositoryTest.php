<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Adapter;

use App\Shared\Domain\Entity\ProcessedMessage;
use App\Shared\Infrastructure\Adapter\MongoDBProcessedMessageRepository;
use App\Tests\Unit\UnitTestCase;
use DateTimeImmutable;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\ODM\MongoDB\DocumentManager;
use Doctrine\ODM\MongoDB\Query\Builder;
use Doctrine\ODM\MongoDB\Query\Query;
use InvalidArgumentException;
use PHPUnit\Framework\MockObject\MockObject;
use RuntimeException;
use stdClass;

final class MongoDBProcessedMessageRepositoryTest extends UnitTestCase
{
    private const TTL_SECONDS = 3600;

    private DocumentManager&MockObject $documentManager;
    private ManagerRegistry&MockObject $registry;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->documentManager = $this->createMock(DocumentManager::class);
        $this->registry = $this->createMock(ManagerRegistry::class);
        $this->registry->method('getManagerForClass')->willReturn($this->documentManager);
    }

    public function testRejectsANonPositiveTtl(): void
    {
        $this->expectException(InvalidArgumentException::class);

        new MongoDBProcessedMessageRepository($this->documentManager, $this->registry, 0);
    }

    public function testHasProcessedIsTrueWhenTheKeyIsStored(): void
    {
        $repository = $this->repositoryFindingCount(1, 'Type:id-1');

        self::assertTrue($repository->hasProcessed('Type', 'id-1'));
    }

    public function testHasProcessedIsFalseWhenTheKeyIsUnknown(): void
    {
        $repository = $this->repositoryFindingCount(0, 'Type:id-1');

        self::assertFalse($repository->hasProcessed('Type', 'id-1'));
    }

    public function testMarkProcessedStoresTheKeyWithItsExpiry(): void
    {
        $before = new DateTimeImmutable();
        $persisted = $this->captureStoredRecord();

        $this->repository()->markProcessed('Type', 'id-1');

        self::assertInstanceOf(ProcessedMessage::class, $persisted->record);
        self::assertSame('Type:id-1', $persisted->record->getId());
        self::assertGreaterThanOrEqual($before, $persisted->record->getProcessedAt());
        self::assertSame(
            self::TTL_SECONDS,
            $persisted->record->getExpiresAt()->getTimestamp()
                - $persisted->record->getProcessedAt()->getTimestamp()
        );
        self::assertSame($persisted->record, $persisted->detached);
    }

    public function testMarkProcessedIgnoresADuplicateKeyByCode(): void
    {
        $this->documentManager->method('flush')
            ->willThrowException(new RuntimeException('duplicate', 11000));
        $this->documentManager->expects($this->once())->method('detach');

        $this->repository()->markProcessed('Type', 'id-1');

        $this->addToAssertionCount(1);
    }

    public function testMarkProcessedIgnoresADuplicateKeyByMessage(): void
    {
        $this->documentManager->method('flush')
            ->willThrowException(new RuntimeException('E11000 duplicate key error'));
        $this->documentManager->expects($this->once())->method('detach');

        $this->repository()->markProcessed('Type', 'id-1');

        $this->addToAssertionCount(1);
    }

    public function testMarkProcessedRethrowsOtherFailures(): void
    {
        $error = new RuntimeException('mongo is down', 1);
        $this->documentManager->method('flush')->willThrowException($error);
        $this->documentManager->expects($this->once())->method('detach');

        $this->expectExceptionObject($error);

        $this->repository()->markProcessed('Type', 'id-1');
    }

    private function captureStoredRecord(): stdClass
    {
        $captured = new stdClass();
        $captured->record = null;
        $captured->detached = null;

        $this->documentManager->expects($this->once())
            ->method('persist')
            ->willReturnCallback(static function (object $record) use ($captured): void {
                $captured->record = $record;
            });
        $this->documentManager->expects($this->once())->method('flush');
        $this->documentManager->expects($this->once())
            ->method('detach')
            ->willReturnCallback(static function (object $record) use ($captured): void {
                $captured->detached = $record;
            });

        return $captured;
    }

    private function repository(): MongoDBProcessedMessageRepository
    {
        return new MongoDBProcessedMessageRepository(
            $this->documentManager,
            $this->registry,
            self::TTL_SECONDS
        );
    }

    private function repositoryFindingCount(
        int $count,
        string $expectedId
    ): MongoDBProcessedMessageRepository {
        $builder = $this->createMock(Builder::class);
        $query = $this->createMock(Query::class);
        $builder->expects($this->once())->method('field')->with('id')->willReturnSelf();
        $builder->expects($this->once())->method('equals')->with($expectedId)->willReturnSelf();
        $builder->expects($this->once())->method('count')->willReturnSelf();
        $builder->expects($this->once())->method('getQuery')->willReturn($query);
        $query->expects($this->once())->method('execute')->willReturn($count);
        $this->documentManager->method('createQueryBuilder')->willReturn($builder);

        return $this->repository();
    }
}
