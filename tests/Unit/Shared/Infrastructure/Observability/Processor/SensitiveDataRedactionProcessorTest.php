<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Observability\Processor;

use App\Shared\Infrastructure\Observability\Processor\SensitiveDataRedactionProcessor;
use App\Tests\Unit\UnitTestCase;
use Monolog\Level;
use Monolog\LogRecord;

final class SensitiveDataRedactionProcessorTest extends UnitTestCase
{
    private const REDACTED = '[REDACTED]';

    private SensitiveDataRedactionProcessor $processor;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->processor = new SensitiveDataRedactionProcessor();
    }

    /**
     * @dataProvider sensitiveKeyProvider
     */
    public function testRedactsSensitiveContextKey(string $key): void
    {
        $result = ($this->processor)($this->record([$key => 'value', 'userId' => 'u-1']));

        self::assertSame(self::REDACTED, $result->context[$key]);
        self::assertSame('u-1', $result->context['userId']);
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function sensitiveKeyProvider(): iterable
    {
        foreach ([
            'email', 'EMAIL', 'attemptedEmail', 'user_email', 'emailAddress',
            'password', 'currentPassword', 'new_password', 'token', 'refresh_token',
            'Refresh-Token', 'accessToken', 'tokenValue', 'secret', 'client_secret',
            'api_key', 'apiKey', 'code', 'Code', 'codes', 'recovery_codes', 'recoveryCode',
            'otp', 'authorization', 'Cookie',
        ] as $key) {
            yield $key => [$key];
        }
    }

    /**
     * @dataProvider harmlessKeyProvider
     */
    public function testKeepsNonSensitiveContextKey(string $key): void
    {
        $result = ($this->processor)($this->record([$key => 'value']));

        self::assertSame('value', $result->context[$key]);
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function harmlessKeyProvider(): iterable
    {
        foreach ([
            'userId', 'sessionId', 'event', 'error_code', 'remainingCodes', 'cache_key',
            'oldTokenRevoked', 'operation', 'timestamp', 'ip', 'provider', 'emailed',
        ] as $key) {
            yield $key => [$key];
        }
    }

    public function testRedactsNestedKeysRecursively(): void
    {
        $result = ($this->processor)($this->record([
            'user' => ['id' => 'u-1', 'profile' => ['Email' => 'a@b.c', 'name' => 'n']],
            'list' => [['token' => 't'], ['safe' => 's']],
        ]));

        self::assertSame(
            [
                'user' => ['id' => 'u-1', 'profile' => ['Email' => self::REDACTED, 'name' => 'n']],
                'list' => [['token' => self::REDACTED], ['safe' => 's']],
            ],
            $result->context
        );
    }

    public function testRedactsWholeValueOfSensitiveKeyEvenWhenArray(): void
    {
        $result = ($this->processor)($this->record(['recovery_codes' => ['a', 'b']]));

        self::assertSame(self::REDACTED, $result->context['recovery_codes']);
    }

    public function testRedactsExtra(): void
    {
        $result = ($this->processor)($this->record([], ['password' => 'p', 'request_id' => 'r']));

        self::assertSame(['password' => self::REDACTED, 'request_id' => 'r'], $result->extra);
    }

    public function testKeepsMessageLevelAndChannelUntouched(): void
    {
        $record = $this->record(['email' => 'a@b.c']);

        $result = ($this->processor)($record);

        self::assertSame($record->message, $result->message);
        self::assertSame($record->level, $result->level);
        self::assertSame($record->channel, $result->channel);
    }

    public function testHandlesIntegerKeysAndScalarValues(): void
    {
        $context = [0 => 'a', 1 => ['b', 2], 'n' => 5, 'z' => null];

        $result = ($this->processor)($this->record($context));

        self::assertSame($context, $result->context);
    }

    /**
     * @param array<array-key, array|object|scalar|null> $context
     * @param array<array-key, array|object|scalar|null> $extra
     */
    private function record(array $context, array $extra = []): LogRecord
    {
        return new LogRecord(
            new \DateTimeImmutable(),
            'app',
            Level::Info,
            'message',
            $context,
            $extra
        );
    }
}
