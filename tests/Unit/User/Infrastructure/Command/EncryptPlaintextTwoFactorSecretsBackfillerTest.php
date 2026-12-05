<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Command;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\User;
use App\User\Infrastructure\Adapter\TwoFactorSecretEncryptor;
use App\User\Infrastructure\Command\EncryptPlaintextTwoFactorSecretsBackfiller;
use ArrayObject;
use Doctrine\ODM\MongoDB\DocumentManager;
use MongoDB\Collection;
use MongoDB\UpdateResult;
use stdClass;

final class EncryptPlaintextTwoFactorSecretsBackfillerTest extends UnitTestCase
{
    private const KEY = 'MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=';
    private const PLAIN = 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP';

    private Collection $users;
    private TwoFactorSecretEncryptor $encryptor;
    private EncryptPlaintextTwoFactorSecretsBackfiller $backfiller;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->users = $this->createMock(Collection::class);
        $documentManager = $this->createMock(DocumentManager::class);
        $documentManager->method('getDocumentCollection')
            ->with(User::class)
            ->willReturn($this->users);
        $this->encryptor = new TwoFactorSecretEncryptor(self::KEY);
        $this->backfiller = new EncryptPlaintextTwoFactorSecretsBackfiller(
            $documentManager,
            $this->encryptor
        );
    }

    public function testQueriesOnlyStringSecretsInStableBatches(): void
    {
        $captured = [];
        $this->users->expects($this->once())->method('find')->willReturnCallback(
            static function (array $filter, array $options) use (&$captured): ArrayCursor {
                $captured = [$filter, $options];

                return new ArrayCursor([]);
            }
        );

        $this->backfiller->backfill(true);

        $this->assertSame([
            ['twoFactorSecret' => ['$type' => 'string']],
            [
                'projection' => ['_id' => 1, 'twoFactorSecret' => 1],
                'sort' => ['_id' => 1],
                'batchSize' => 100,
            ],
        ], $captured);
    }

    public function testEncryptsPlainTextSecretWithAConditionalWrite(): void
    {
        $this->users->method('find')->willReturn(new ArrayCursor([$this->user('u1', self::PLAIN)]));
        $written = [];
        $this->users->expects($this->once())->method('updateOne')->willReturnCallback(
            function (array $filter, array $update) use (&$written): UpdateResult {
                $written = [$filter, $update];

                return $this->updateResult(1);
            }
        );

        $result = $this->backfiller->backfill(false);

        $this->assertSame(
            ['plainText' => 1, 'encrypted' => 1, 'unrecognized' => [], 'dryRun' => false],
            $result
        );
        $this->assertSame(['_id' => 'u1', 'twoFactorSecret' => self::PLAIN], $written[0]);
        $this->assertSame(
            self::PLAIN,
            $this->encryptor->decrypt($written[1]['$set']['twoFactorSecret'])
        );
    }

    public function testDryRunCountsWithoutWriting(): void
    {
        $this->users->method('find')->willReturn(new ArrayCursor([$this->user('u1', self::PLAIN)]));
        $this->users->expects($this->never())->method('updateOne');

        $result = $this->backfiller->backfill(true);

        $this->assertSame(
            ['plainText' => 1, 'encrypted' => 0, 'unrecognized' => [], 'dryRun' => true],
            $result
        );
    }

    public function testLeavesAlreadyEncryptedSecretsAlone(): void
    {
        $encrypted = $this->encryptor->encrypt(self::PLAIN);
        $this->users->method('find')->willReturn(new ArrayCursor([$this->user('u1', $encrypted)]));
        $this->users->expects($this->never())->method('updateOne');

        $result = $this->backfiller->backfill(false);

        $this->assertSame(
            ['plainText' => 0, 'encrypted' => 0, 'unrecognized' => [], 'dryRun' => false],
            $result
        );
    }

    public function testReportsValuesThatAreNeitherEncryptedNorBase32(): void
    {
        $foreign = (new TwoFactorSecretEncryptor(
            'ZmVkY2JhOTg3NjU0MzIxMGZlZGNiYTk4NzY1NDMyMTA='
        ))->encrypt(self::PLAIN);
        $this->users->method('find')->willReturn(new ArrayCursor([
            $this->user('u1', $foreign),
            $this->user('u2', 'jbswy3dpehpk3pxp'),
            $this->user('u3', 'SHORT234'),
            $this->user('u3b', 'JBSWY3DPEHPK3PX'),
            $this->user('u3c', 'JBSWY3DPEHPK3PXP======='),
            $this->user('u4', self::PLAIN . 'x'),
            $this->user('u5', ''),
            ['_id' => 7, 'twoFactorSecret' => 'not a secret'],
        ]));
        $this->users->expects($this->never())->method('updateOne');

        $result = $this->backfiller->backfill(false);

        $this->assertSame(
            ['u1', 'u2', 'u3', 'u3b', 'u3c', 'u4', 'u5', 'unknown'],
            $result['unrecognized']
        );
        $this->assertSame(0, $result['plainText']);
    }

    public function testAcceptsPaddedBase32AndCountsOnlyModifiedWrites(): void
    {
        $this->users->method('find')->willReturn(new ArrayCursor([
            $this->user('u1', 'JBSWY3DPEHPK3PXP======'),
            new ArrayObject(['_id' => 'u2', 'twoFactorSecret' => self::PLAIN]),
            $this->user('u3', self::PLAIN),
        ]));
        $this->users->method('updateOne')->willReturnOnConsecutiveCalls(
            $this->updateResult(1),
            $this->updateResult(0),
            $this->updateResult(1)
        );

        $result = $this->backfiller->backfill(false);

        $this->assertSame(3, $result['plainText']);
        $this->assertSame(2, $result['encrypted']);
    }

    public function testIgnoresMalformedDocuments(): void
    {
        $this->users->method('find')->willReturn(new ArrayCursor([
            ['_id' => 'u1'],
            new stdClass(),
            new ArrayObject(['_id' => 'u2']),
            ['_id' => 'u3', 'twoFactorSecret' => 42],
        ]));
        $this->users->expects($this->never())->method('updateOne');

        $result = $this->backfiller->backfill(false);

        $this->assertSame(
            ['plainText' => 0, 'encrypted' => 0, 'unrecognized' => [], 'dryRun' => false],
            $result
        );
    }

    /** @return array{_id: string, twoFactorSecret: string} */
    private function user(string $id, string $secret): array
    {
        return ['_id' => $id, 'twoFactorSecret' => $secret];
    }

    private function updateResult(int $modified): UpdateResult
    {
        $result = $this->createMock(UpdateResult::class);
        $result->method('getModifiedCount')->willReturn($modified);

        return $result;
    }
}
