<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Adapter;

use App\Shared\Domain\Entity\ProcessedMessage;
use App\Shared\Domain\ValueObject\ClaimResult;
use App\Shared\Infrastructure\Adapter\MongoDBProcessedMessageRepository;
use App\Tests\Unit\UnitTestCase;
use Doctrine\ODM\MongoDB\DocumentManager;
use InvalidArgumentException;
use MongoDB\BSON\UTCDateTime;
use MongoDB\Collection;
use MongoDB\InsertOneResult;
use MongoDB\UpdateResult;
use PHPUnit\Framework\MockObject\MockObject;
use RuntimeException;
use stdClass;

final class MongoDBProcessedMessageRepositoryTest extends UnitTestCase
{
    private const TTL_SECONDS = 3600;
    private const LEASE_SECONDS = 300;
    private const UUID_PATTERN = '/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/';

    private Collection&MockObject $collection;
    private MongoDBProcessedMessageRepository $repository;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->collection = $this->createMock(Collection::class);
        $documentManager = $this->createMock(DocumentManager::class);
        $documentManager->method('getDocumentCollection')
            ->with(ProcessedMessage::class)
            ->willReturn($this->collection);
        $this->repository = new MongoDBProcessedMessageRepository(
            $documentManager,
            self::TTL_SECONDS,
            self::LEASE_SECONDS
        );
    }

    /**
     * @dataProvider invalidSecondsProvider
     */
    public function testRejectsANonPositiveTtlOrLease(int $ttl, int $lease): void
    {
        $this->expectException(InvalidArgumentException::class);

        new MongoDBProcessedMessageRepository(
            $this->createMock(DocumentManager::class),
            $ttl,
            $lease
        );
    }

    /**
     * @return iterable<string, array{int, int}>
     */
    public static function invalidSecondsProvider(): iterable
    {
        yield 'zero ttl' => [0, 300];
        yield 'negative ttl' => [-1, 300];
        yield 'zero lease' => [3600, 0];
        yield 'negative lease' => [3600, -1];
    }

    public function testClaimInsertsAProcessingRecordWithALease(): void
    {
        $inserted = $this->captureInsert();
        $before = time();

        $claim = $this->repository->claim('Type', 'id-1');

        self::assertSame(ClaimResult::Claimed, $claim->result);
        self::assertMatchesRegularExpression(self::UUID_PATTERN, $claim->token);
        self::assertSame($claim->token, $inserted->document['token']);
        self::assertSame('Type:id-1', $inserted->document['_id']);
        self::assertSame('processing', $inserted->document['status']);
        $this->assertExpiresInSeconds(
            $inserted->document['expires_at'],
            $before,
            self::LEASE_SECONDS
        );
    }

    public function testClaimTakesOverAnExpiredLease(): void
    {
        $filter = $this->captureTakeover();
        $before = time();
        $this->duplicateClaimBy(new RuntimeException('duplicate', 11000));
        $this->collection->expects($this->never())->method('countDocuments');

        $claim = $this->repository->claim('Type', 'id-1');

        self::assertSame(ClaimResult::Claimed, $claim->result);
        self::assertMatchesRegularExpression(self::UUID_PATTERN, $claim->token);
        self::assertSame($claim->token, $filter->update['$set']['token']);
        self::assertSame('Type:id-1', $filter->criteria['_id']);
        self::assertSame('processing', $filter->criteria['status']);
        $this->assertExpiresInSeconds($filter->criteria['expires_at']['$lt'], $before, 0);
        $this->assertExpiresInSeconds(
            $filter->update['$set']['expires_at'],
            $before,
            self::LEASE_SECONDS
        );
    }

    public function testClaimIsAlreadyProcessedWhenTheRecordIsDone(): void
    {
        $this->duplicateClaimBy(new RuntimeException('E11000 duplicate key error'));
        $this->collection->method('findOneAndUpdate')->willReturn(null);
        $this->collection->expects($this->once())
            ->method('countDocuments')
            ->with(['_id' => 'Type:id-1', 'status' => 'done'])
            ->willReturn(1);

        $claim = $this->repository->claim('Type', 'id-1');

        self::assertSame(ClaimResult::AlreadyProcessed, $claim->result);
        self::assertSame('', $claim->token);
    }

    public function testClaimIsBusyWhileAnotherWorkerHoldsTheLease(): void
    {
        $this->duplicateClaimBy(new RuntimeException('duplicate', 11000));
        $this->collection->method('findOneAndUpdate')->willReturn(null);
        $this->collection->method('countDocuments')->willReturn(0);

        $claim = $this->repository->claim('Type', 'id-1');

        self::assertSame(ClaimResult::Busy, $claim->result);
        self::assertSame('', $claim->token);
    }

    public function testClaimRethrowsAFailureThatIsNotADuplicateKey(): void
    {
        $error = new RuntimeException('mongo is down', 1);
        $this->duplicateClaimBy($error);
        $this->collection->expects($this->never())->method('findOneAndUpdate');

        $this->expectExceptionObject($error);

        $this->repository->claim('Type', 'id-1');
    }

    public function testCompleteMarksAProcessingRecordDoneForTheRetentionPeriod(): void
    {
        $captured = $this->captureUpdate();
        $before = time();

        $this->repository->complete('Type', 'id-1', 'token-1');

        self::assertSame(
            ['_id' => 'Type:id-1', 'status' => 'processing', 'token' => 'token-1'],
            $captured->criteria
        );
        self::assertSame('done', $captured->update['$set']['status']);
        $this->assertExpiresInSeconds(
            $captured->update['$set']['expires_at'],
            $before,
            self::TTL_SECONDS
        );
    }

    public function testReleaseDeletesOnlyTheProcessingRecordOfTheToken(): void
    {
        $this->collection->expects($this->once())
            ->method('deleteOne')
            ->with(['_id' => 'Type:id-1', 'status' => 'processing', 'token' => 'token-1']);

        $this->repository->release('Type', 'id-1', 'token-1');
    }

    private function captureInsert(): stdClass
    {
        $inserted = new stdClass();
        $this->collection->expects($this->once())
            ->method('insertOne')
            ->willReturnCallback(
                function (array $document) use ($inserted): InsertOneResult {
                    $inserted->document = $document;

                    return $this->createMock(InsertOneResult::class);
                }
            );

        return $inserted;
    }

    private function captureUpdate(): stdClass
    {
        $captured = new stdClass();
        $this->collection->expects($this->once())
            ->method('updateOne')
            ->willReturnCallback(
                function (array $criteria, array $update) use ($captured): UpdateResult {
                    $captured->criteria = $criteria;
                    $captured->update = $update;

                    return $this->createMock(UpdateResult::class);
                }
            );

        return $captured;
    }

    private function captureTakeover(): stdClass
    {
        $filter = new stdClass();
        $this->collection->expects($this->once())
            ->method('findOneAndUpdate')
            ->willReturnCallback(
                static function (array $criteria, array $update) use ($filter): array {
                    $filter->criteria = $criteria;
                    $filter->update = $update;

                    return ['_id' => 'Type:id-1'];
                }
            );

        return $filter;
    }

    private function duplicateClaimBy(RuntimeException $error): void
    {
        $this->collection->expects($this->once())
            ->method('insertOne')
            ->willThrowException($error);
    }

    private function assertExpiresInSeconds(
        UTCDateTime $expiresAt,
        int $before,
        int $seconds
    ): void {
        $timestamp = $expiresAt->toDateTime()->getTimestamp();

        self::assertGreaterThanOrEqual($before + $seconds, $timestamp);
        self::assertLessThanOrEqual(time() + $seconds, $timestamp);
    }
}
