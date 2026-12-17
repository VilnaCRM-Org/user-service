<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Command;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\User;
use App\User\Infrastructure\Command\BackfillSocialAccountsHasPasswordBackfiller;
use ArrayObject;
use Doctrine\ODM\MongoDB\DocumentManager;
use MongoDB\BSON\UTCDateTime;
use MongoDB\Collection;
use MongoDB\UpdateResult;
use PHPUnit\Framework\Attributes\DataProvider;

final class BackfillSocialAccountsHasPasswordBackfillerTest extends UnitTestCase
{
    private const CREATED_MS = 1_700_000_000_000;

    private Collection $users;
    private Collection $identities;
    private BackfillSocialAccountsHasPasswordBackfiller $backfiller;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->users = $this->createMock(Collection::class);
        $this->identities = $this->createMock(Collection::class);
        $documentManager = $this->createMock(DocumentManager::class);
        $documentManager->method('getDocumentCollection')->willReturnCallback(
            fn (string $class): Collection => $class === User::class
                ? $this->users
                : $this->identities
        );
        $this->backfiller = new BackfillSocialAccountsHasPasswordBackfiller($documentManager);
    }

    public function testReadsIdentitiesWithTheExactProjectionAndBatchSize(): void
    {
        $captured = [];
        $this->identities->expects($this->once())->method('find')->willReturnCallback(
            static function (array $filter, array $options) use (&$captured): ArrayCursor {
                $captured = [$filter, $options];

                return new ArrayCursor([]);
            }
        );

        $this->backfiller->backfill(true);

        $options = [
            'projection' => ['_id' => 0, 'user_id' => 1, 'created_at' => 1],
            'sort' => ['user_id' => 1],
            'batchSize' => 100,
        ];
        $this->assertSame([[], $options], $captured);
    }

    public function testSumsMatchedAndModifiedCountsAcrossBatches(): void
    {
        $ids = [];
        $documents = [];
        for ($i = 0; $i < 150; ++$i) {
            $ids[] = $this->uuidV7At(self::CREATED_MS + $i);
            $documents[] = $this->identity($ids[$i], self::CREATED_MS + $i);
        }
        $this->identities->method('find')->willReturn(new ArrayCursor($documents));
        $this->stubUsersEchoingFilterIds();

        $result = $this->backfiller->backfill(false);

        $this->assertSame(['matched' => 150, 'modified' => 150, 'dryRun' => false], $result);
    }

    public function testKeepsTheIdentitiesOfOneUserTogetherAtTheBatchBoundary(): void
    {
        $documents = [];
        for ($i = 0; $i < 100; ++$i) {
            $id = $this->uuidV7At(self::CREATED_MS + $i);
            $documents[] = $this->identity($id, self::CREATED_MS + $i);
        }
        $documents[] = $this->identity($id, self::CREATED_MS + 99);
        $documents[] = $this->identity($this->uuidV7At(self::CREATED_MS + 100), self::CREATED_MS);
        $this->identities->method('find')->willReturn(new ArrayCursor($documents));
        $queries = $this->captureUserQueries();

        $this->backfiller->backfill(true);

        $sizes = array_map(
            static fn (array $query): int => count($query[0]['_id']['$in']),
            $queries->getArrayCopy()
        );
        $this->assertSame([100, 1], $sizes);
    }

    public function testDryRunSumsMatchedAcrossBatchesWithoutModifying(): void
    {
        $documents = [];
        for ($i = 0; $i < 120; ++$i) {
            $id = $this->uuidV7At(self::CREATED_MS + $i);
            $documents[] = $this->identity($id, self::CREATED_MS);
        }
        $this->identities->method('find')->willReturn(new ArrayCursor($documents));
        $this->stubUsersEchoingFilterIds();
        $this->users->expects($this->never())->method('updateMany');

        $result = $this->backfiller->backfill(true);

        $this->assertSame(['matched' => 120, 'modified' => 0, 'dryRun' => true], $result);
    }

    public function testSkipsMalformedIdentitiesButKeepsReadingTheValidOnes(): void
    {
        $valid = $this->uuidV7At(self::CREATED_MS);
        $this->identities->method('find')->willReturn(new ArrayCursor([
            ['user_id' => 42, 'created_at' => new UTCDateTime(self::CREATED_MS)],
            ['user_id' => 'no-date'],
            ['user_id' => 'wrong-date', 'created_at' => 'yesterday'],
            $this->identity($valid, self::CREATED_MS),
        ]));
        $filters = $this->captureUserQueries();

        $this->backfiller->backfill(true);

        $query = ['_id' => ['$in' => [$valid]], 'hasPassword' => null];
        $this->assertSame([[$query, ['projection' => ['_id' => 1]]]], $filters->getArrayCopy());
    }

    public function testKeepsTheEarliestIdentityWhenItComesFirst(): void
    {
        $id = $this->uuidV7At(self::CREATED_MS);
        $this->identities->method('find')->willReturn(new ArrayCursor([
            $this->identity($id, self::CREATED_MS + 1000),
            $this->identity($id, self::CREATED_MS + 86_400_000),
        ]));
        $this->stubUsersEchoingFilterIds();

        $result = $this->backfiller->backfill(true);

        $this->assertSame(1, $result['matched']);
    }

    public function testIdentitiesLinkedFirstDecideEvenWhenALaterOneIsClose(): void
    {
        $id = $this->uuidV7At(self::CREATED_MS);
        $this->identities->method('find')->willReturn(new ArrayCursor([
            $this->identity($id, self::CREATED_MS - 86_400_000),
            $this->identity($id, self::CREATED_MS),
        ]));
        $this->stubUsersEchoingFilterIds();

        $result = $this->backfiller->backfill(true);

        $this->assertSame(0, $result['matched']);
    }

    public function testMatchesAnUpperCaseUuidV7LikeItsLowerCaseForm(): void
    {
        $id = strtoupper($this->uuidV7At(self::CREATED_MS));
        $this->identities->method('find')->willReturn(
            new ArrayCursor([$this->identity($id, self::CREATED_MS)])
        );
        $this->stubUsersEchoingFilterIds();

        $result = $this->backfiller->backfill(true);

        $this->assertSame(1, $result['matched']);
    }

    public function testNeverMarksAUserThatHasNoIdentityTime(): void
    {
        $stray = $this->uuidV7At(self::CREATED_MS);
        $linked = $this->uuidV7At(self::CREATED_MS + 1);
        $this->identities->method('find')->willReturn(
            new ArrayCursor([$this->identity($linked, self::CREATED_MS + 1)])
        );
        $this->users->method('find')->willReturn(new ArrayCursor([['_id' => $stray]]));
        $this->users->expects($this->never())->method('updateMany');

        $result = $this->backfiller->backfill(false);

        $this->assertSame(['matched' => 0, 'modified' => 0, 'dryRun' => false], $result);
    }

    public function testNeverMarksANonV7IdEvenWhenTheIdentityTimeMatchesItsPrefix(): void
    {
        $id = '017f22e2-79b0-4cc3-98c4-dc0c0c07398f';
        $this->identities->method('find')->willReturn(
            new ArrayCursor([$this->identity($id, 0x017f22e279b0)])
        );
        $this->stubUsersEchoingFilterIds();
        $this->users->expects($this->never())->method('updateMany');

        $result = $this->backfiller->backfill(false);

        $this->assertSame(['matched' => 0, 'modified' => 0, 'dryRun' => false], $result);
    }

    #[DataProvider('creationGapProvider')]
    public function testAcceptsTheCreationGapUpToTheMaximumOnly(int $gapMs, int $matched): void
    {
        $id = $this->uuidV7At(self::CREATED_MS);
        $this->identities->method('find')->willReturn(
            new ArrayCursor([$this->identity($id, self::CREATED_MS + $gapMs)])
        );
        $this->stubUsersEchoingFilterIds();

        $result = $this->backfiller->backfill(true);

        $this->assertSame($matched, $result['matched']);
    }

    /** @return array<string, array{int, int}> */
    public static function creationGapProvider(): array
    {
        return [
            'exactly the maximum after' => [300_000, 1],
            'one past the maximum after' => [300_001, 0],
            'exactly the maximum before' => [-300_000, 1],
            'one past the maximum before' => [-300_001, 0],
        ];
    }

    public function testReadsArrayAccessDocumentsAndMarksOnlyTheMatchedUser(): void
    {
        $id = $this->uuidV7At(self::CREATED_MS);
        $this->identities->method('find')->willReturn(new ArrayCursor([
            new ArrayObject(['user_id' => $id]),
            new ArrayObject($this->identity($id, self::CREATED_MS)),
        ]));
        $this->users->method('find')->willReturn(
            new ArrayCursor([new ArrayObject([]), new ArrayObject(['_id' => $id])])
        );
        $updates = $this->captureUpdates();

        $result = $this->backfiller->backfill(false);

        $update = [['_id' => ['$in' => [$id]], 'hasPassword' => null]];
        $update[] = ['$set' => ['hasPassword' => false]];
        $this->assertSame(['matched' => 1, 'modified' => 1, 'dryRun' => false], $result);
        $this->assertSame([$update], $updates->getArrayCopy());
    }

    /** @return ArrayObject<int, list<array<array-key, array<array-key, scalar|array>>>> */
    private function captureUpdates(): ArrayObject
    {
        $updates = new ArrayObject();
        $this->users->method('updateMany')->willReturnCallback(
            function (array $filter, array $update) use ($updates): UpdateResult {
                $updates->append([$filter, $update]);
                $result = $this->createMock(UpdateResult::class);
                $result->method('getModifiedCount')->willReturn(1);

                return $result;
            }
        );

        return $updates;
    }

    /**
     * @return ArrayObject<int, list<array<array-key, array<array-key, scalar|array>>>>
     */
    private function captureUserQueries(): ArrayObject
    {
        $filters = new ArrayObject();
        $this->users->method('find')->willReturnCallback(
            static function (array $filter, array $options) use ($filters): ArrayCursor {
                $filters->append([$filter, $options]);

                return new ArrayCursor([]);
            }
        );

        return $filters;
    }

    private function stubUsersEchoingFilterIds(): void
    {
        $this->users->method('find')->willReturnCallback(
            static fn (array $filter): ArrayCursor => new ArrayCursor(
                array_map(
                    static fn (string $id): array => ['_id' => $id],
                    $filter['_id']['$in']
                )
            )
        );
        $this->users->method('updateMany')->willReturnCallback(
            function (array $filter): UpdateResult {
                $result = $this->createMock(UpdateResult::class);
                $result->method('getModifiedCount')->willReturn(count($filter['_id']['$in']));

                return $result;
            }
        );
    }

    /** @return array{user_id: string, created_at: UTCDateTime} */
    private function identity(string $userId, int $createdMs): array
    {
        return ['user_id' => $userId, 'created_at' => new UTCDateTime($createdMs)];
    }

    private function uuidV7At(int $millis): string
    {
        $hex = str_pad(dechex($millis), 12, '0', STR_PAD_LEFT);

        return sprintf(
            '%s-%s-7abc-8def-0123456789ab',
            substr($hex, 0, 8),
            substr($hex, 8, 4)
        );
    }
}
