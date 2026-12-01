<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Command;

use ArrayObject;
use stdClass;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Tester\CommandTester;

final class AssertPasskeyProductionReadinessCommandTest extends
    AssertPasskeyProductionReadinessCommandTestCase
{
    public function testExecuteSucceedsWhenConfigurationAndIndexesAreReady(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            $this->requiredCredentialIndexes(),
            $this->requiredChallengeIndexes()
        ));

        self::assertSame(Command::SUCCESS, $tester->execute([]));
        self::assertStringContainsString(
            'Passkey production readiness verified.',
            $tester->getDisplay()
        );
    }

    public function testExecuteFailsWhenCredentialUniqueIndexIsMissing(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            [
                $this->index(['credential_id' => 1]),
                $this->index(['user_id' => 1]),
            ],
            $this->requiredChallengeIndexes()
        ));

        self::assertSame(Command::FAILURE, $tester->execute([]));
        self::assertStringContainsString(
            'Passkey production readiness check failed.',
            $tester->getDisplay()
        );
        self::assertStringContainsString(
            'Missing unique credential_id index on passkey_credentials.',
            $tester->getDisplay()
        );
    }

    public function testExecuteFailsWhenCredentialUserIdIndexIsMissing(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            [
                $this->uniqueIndex(['credential_id' => 1]),
            ],
            $this->requiredChallengeIndexes()
        ));

        self::assertSame(Command::FAILURE, $tester->execute([]));
        self::assertStringContainsString(
            'Missing user_id lookup index on passkey_credentials.',
            $tester->getDisplay()
        );
    }

    public function testExecuteFailsWhenChallengeLookupIndexIsMissing(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            $this->requiredCredentialIndexes(),
            [
                $this->ttlIndex(['expires_at' => 1], 0),
            ]
        ));

        self::assertSame(Command::FAILURE, $tester->execute([]));
        self::assertStringContainsString(
            'Missing purpose and user_id lookup index on passkey_challenges.',
            $tester->getDisplay()
        );
    }

    public function testExecuteFailsWhenChallengeTtlIndexIsMissing(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            $this->requiredCredentialIndexes(),
            [
                $this->index(['purpose' => 1, 'user_id' => 1]),
                $this->ttlIndex(['expires_at' => 1], 60),
            ]
        ));

        self::assertSame(Command::FAILURE, $tester->execute([]));
        self::assertStringContainsString(
            'Missing expires_at TTL index on passkey_challenges.',
            $tester->getDisplay()
        );
    }

    public function testExecuteFailsWhenCredentialUniqueIndexIsPartial(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            [
                $this->uniqueIndex(
                    ['credential_id' => 1],
                    ['partialFilterExpression' => ['credential_id' => ['$exists' => true]]]
                ),
                $this->index(['user_id' => 1]),
            ],
            $this->requiredChallengeIndexes()
        ));

        self::assertSame(Command::FAILURE, $tester->execute([]));
        self::assertStringContainsString(
            'Missing unique credential_id index on passkey_credentials.',
            $tester->getDisplay()
        );
    }

    public function testExecuteFailsWhenCredentialUniqueIndexIsSparse(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            [
                $this->uniqueIndex(['credential_id' => 1], ['sparse' => true]),
                $this->index(['user_id' => 1]),
            ],
            $this->requiredChallengeIndexes()
        ));

        self::assertSame(Command::FAILURE, $tester->execute([]));
        self::assertStringContainsString(
            'Missing unique credential_id index on passkey_credentials.',
            $tester->getDisplay()
        );
    }

    public function testExecuteFailsWhenCredentialUniqueIndexHasCustomCollation(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            [
                $this->uniqueIndex(
                    ['credential_id' => 1],
                    ['collation' => ['locale' => 'en', 'strength' => 2]]
                ),
                $this->index(['user_id' => 1]),
            ],
            $this->requiredChallengeIndexes()
        ));

        self::assertSame(Command::FAILURE, $tester->execute([]));
        self::assertStringContainsString(
            'Missing unique credential_id index on passkey_credentials.',
            $tester->getDisplay()
        );
    }

    public function testExecuteFailsWhenChallengeTtlIndexIsHidden(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            $this->requiredCredentialIndexes(),
            [
                $this->index(['purpose' => 1, 'user_id' => 1]),
                $this->ttlIndex(['expires_at' => 1], 0, ['hidden' => true]),
            ]
        ));

        self::assertSame(Command::FAILURE, $tester->execute([]));
        self::assertStringContainsString(
            'Missing expires_at TTL index on passkey_challenges.',
            $tester->getDisplay()
        );
    }

    public function testExecuteIgnoresUnexpectedIndexEntries(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            [
                new stdClass(),
                ...$this->requiredCredentialIndexes(),
            ],
            [
                new stdClass(),
                ...$this->requiredChallengeIndexes(),
            ]
        ));

        self::assertSame(Command::SUCCESS, $tester->execute([]));
        self::assertStringContainsString(
            'Passkey production readiness verified.',
            $tester->getDisplay()
        );
    }

    public function testExecuteIgnoresMalformedArrayAccessIndexEntries(): void
    {
        $tester = new CommandTester($this->createCommand(
            $this->createValidConfiguration(),
            [
                new ArrayObject(['name' => 'credential_id']),
                new ArrayObject(['key' => 'credential_id']),
                new ArrayObject(['key' => [0 => 1]]),
                new ArrayObject(['key' => ['credential_id' => 'ascending']]),
                ...$this->requiredCredentialIndexes(),
            ],
            $this->requiredChallengeIndexes()
        ));

        self::assertSame(Command::SUCCESS, $tester->execute([]));
        self::assertStringContainsString(
            'Passkey production readiness verified.',
            $tester->getDisplay()
        );
    }
}
