<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Command;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\User;
use App\User\Infrastructure\Command\BackfillSocialAccountsHasPasswordBackfiller;
use App\User\Infrastructure\Command\BackfillSocialAccountsHasPasswordCommand;
use Doctrine\ODM\MongoDB\DocumentManager;
use MongoDB\BSON\UTCDateTime;
use MongoDB\Collection;
use MongoDB\UpdateResult;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Tester\CommandTester;

final class BackfillSocialAccountsHasPasswordCommandTest extends UnitTestCase
{
    private const CREATED_MS = 1_700_000_000_000;

    private Collection $users;
    private Collection $identities;
    private CommandTester $tester;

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
        $this->tester = new CommandTester(new BackfillSocialAccountsHasPasswordCommand(
            new BackfillSocialAccountsHasPasswordBackfiller($documentManager)
        ));
    }

    public function testMarksAccountsCreatedTogetherWithTheirSocialIdentity(): void
    {
        $id = $this->uuidV7At(self::CREATED_MS - 2000);
        $this->identities->method('find')->willReturn(new ArrayCursor([
            $this->identity($id, self::CREATED_MS),
        ]));
        $this->users->method('find')->willReturn(new ArrayCursor([['_id' => $id]]));
        $result = $this->createMock(UpdateResult::class);
        $result->method('getModifiedCount')->willReturn(1);
        $this->users->expects($this->once())
            ->method('updateMany')
            ->with(
                ['_id' => ['$in' => [$id]], 'hasPassword' => ['$exists' => false]],
                ['$set' => ['hasPassword' => false]]
            )
            ->willReturn($result);

        $this->assertSame(Command::SUCCESS, $this->tester->execute([]));
        $this->assertStringContainsString(
            'Marked 1 of 1 social accounts as having no password.',
            $this->tester->getDisplay()
        );
    }

    public function testDryRunCountsWithoutWriting(): void
    {
        $id = $this->uuidV7At(self::CREATED_MS);
        $this->identities->method('find')->willReturn(new ArrayCursor([
            $this->identity($id, self::CREATED_MS),
        ]));
        $this->users->method('find')->willReturn(new ArrayCursor([['_id' => $id]]));
        $this->users->expects($this->never())->method('updateMany');

        $this->assertSame(Command::SUCCESS, $this->tester->execute(['--dry-run' => true]));
        $this->assertStringContainsString(
            'Dry run completed: 1 social accounts would be marked without a password.',
            $this->tester->getDisplay()
        );
    }

    public function testKeepsAccountsLinkedToAnIdentityLongAfterTheirCreation(): void
    {
        $id = $this->uuidV7At(self::CREATED_MS - 86_400_000);
        $this->identities->method('find')->willReturn(new ArrayCursor([
            $this->identity($id, self::CREATED_MS),
        ]));
        $this->users->method('find')->willReturn(new ArrayCursor([['_id' => $id]]));
        $this->users->expects($this->never())->method('updateMany');

        $this->tester->execute([]);

        $this->assertStringContainsString('Marked 0 of 0', $this->tester->getDisplay());
    }

    public function testUsesTheEarliestIdentityOfAUser(): void
    {
        $id = $this->uuidV7At(self::CREATED_MS);
        $this->identities->method('find')->willReturn(new ArrayCursor([
            $this->identity($id, self::CREATED_MS + 86_400_000),
            $this->identity($id, self::CREATED_MS + 1000),
        ]));
        $this->users->method('find')->willReturn(new ArrayCursor([['_id' => $id]]));
        $result = $this->createMock(UpdateResult::class);
        $result->method('getModifiedCount')->willReturn(1);
        $this->users->expects($this->once())->method('updateMany')->willReturn($result);

        $this->tester->execute([]);

        $this->assertStringContainsString('Marked 1 of 1', $this->tester->getDisplay());
    }

    public function testIgnoresNonV7IdsAndMalformedDocuments(): void
    {
        $v4 = '8be90127-9840-4235-a6da-39b8debfb110';
        $this->identities->method('find')->willReturn(new ArrayCursor([
            $this->identity($v4, self::CREATED_MS),
            ['user_id' => 'no-date'],
            ['created_at' => new UTCDateTime(self::CREATED_MS)],
            new \ArrayObject(['user_id' => $v4, 'created_at' => new UTCDateTime(self::CREATED_MS)]),
            new \stdClass(),
        ]));
        $this->users->method('find')->willReturn(new ArrayCursor([
            ['_id' => $v4],
            ['_id' => 42],
            ['other' => 'field'],
            new \ArrayObject(['_id' => $v4]),
            new \stdClass(),
        ]));
        $this->users->expects($this->never())->method('updateMany');

        $this->tester->execute([]);

        $this->assertStringContainsString('Marked 0 of 0', $this->tester->getDisplay());
    }

    public function testReportsZeroWhenTheDriverGivesNoModifiedCount(): void
    {
        $id = $this->uuidV7At(self::CREATED_MS);
        $this->identities->method('find')->willReturn(new ArrayCursor([
            $this->identity($id, self::CREATED_MS),
        ]));
        $this->users->method('find')->willReturn(new ArrayCursor([['_id' => $id]]));
        $result = $this->createMock(UpdateResult::class);
        $result->method('getModifiedCount')->willReturn(null);
        $this->users->method('updateMany')->willReturn($result);

        $this->tester->execute([]);

        $this->assertStringContainsString('Marked 0 of 1', $this->tester->getDisplay());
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
