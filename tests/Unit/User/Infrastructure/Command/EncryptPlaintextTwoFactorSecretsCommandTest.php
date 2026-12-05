<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Command;

use App\Tests\Unit\UnitTestCase;
use App\User\Infrastructure\Adapter\TwoFactorSecretEncryptor;
use App\User\Infrastructure\Command\EncryptPlaintextTwoFactorSecretsBackfiller;
use App\User\Infrastructure\Command\EncryptPlaintextTwoFactorSecretsCommand;
use Doctrine\ODM\MongoDB\DocumentManager;
use MongoDB\Collection;
use MongoDB\UpdateResult;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Tester\CommandTester;

final class EncryptPlaintextTwoFactorSecretsCommandTest extends UnitTestCase
{
    private const PLAIN = 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP';

    private Collection $users;
    private CommandTester $tester;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->users = $this->createMock(Collection::class);
        $documentManager = $this->createMock(DocumentManager::class);
        $documentManager->method('getDocumentCollection')->willReturn($this->users);
        $this->tester = new CommandTester(new EncryptPlaintextTwoFactorSecretsCommand(
            new EncryptPlaintextTwoFactorSecretsBackfiller(
                $documentManager,
                new TwoFactorSecretEncryptor('MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=')
            )
        ));
    }

    public function testEncryptsAndReportsTheCounts(): void
    {
        $this->users->method('find')->willReturn(new ArrayCursor([
            ['_id' => 'u1', 'twoFactorSecret' => self::PLAIN],
        ]));
        $result = $this->createMock(UpdateResult::class);
        $result->method('getModifiedCount')->willReturn(1);
        $this->users->expects($this->once())->method('updateOne')->willReturn($result);

        $this->assertSame(Command::SUCCESS, $this->tester->execute([]));
        $this->assertStringContainsString(
            'Encrypted 1 of 1 plain-text two-factor secrets.',
            $this->tester->getDisplay()
        );
    }

    public function testDryRunWritesNothing(): void
    {
        $this->users->method('find')->willReturn(new ArrayCursor([
            ['_id' => 'u1', 'twoFactorSecret' => self::PLAIN],
        ]));
        $this->users->expects($this->never())->method('updateOne');

        $this->assertSame(Command::SUCCESS, $this->tester->execute(['--dry-run' => true]));
        $this->assertStringContainsString(
            'Dry run completed: 1 plain-text two-factor secrets would be encrypted.',
            $this->tester->getDisplay()
        );
    }

    public function testFailsAndListsUnrecognizedSecrets(): void
    {
        $this->users->method('find')->willReturn(new ArrayCursor([
            ['_id' => 'u1', 'twoFactorSecret' => 'garbage'],
            ['_id' => 'u2', 'twoFactorSecret' => 'also garbage'],
        ]));
        $this->users->expects($this->never())->method('updateOne');

        $this->assertSame(Command::FAILURE, $this->tester->execute([]));
        $display = preg_replace('/\s+/', ' ', $this->tester->getDisplay()) ?? '';
        $this->assertStringContainsString('Encrypted 0 of 0', $display);
        $this->assertStringContainsString('2 two-factor secrets are neither encrypted', $display);
        $this->assertStringContainsString('left as is: u1, u2', $display);
    }
}
