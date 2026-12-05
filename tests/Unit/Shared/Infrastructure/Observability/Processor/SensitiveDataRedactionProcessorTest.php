<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Observability\Processor;

use App\Shared\Infrastructure\Observability\Processor\KeyDeduplicator;
use App\Shared\Infrastructure\Observability\Processor\ObjectReducer;
use App\Shared\Infrastructure\Observability\Processor\SensitiveDataRedactionProcessor;
use App\Tests\Unit\UnitTestCase;

final class SensitiveDataRedactionProcessorTest extends UnitTestCase
{
    private const REDACTED = '[REDACTED]';

    private SensitiveDataRedactionProcessor $processor;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->processor = new SensitiveDataRedactionProcessor(
            new ObjectReducer(),
            new KeyDeduplicator()
        );
    }

    /**
     * @dataProvider sensitiveKeyProvider
     */
    public function testRedactsSensitiveContextKey(string $key): void
    {
        $userId = $this->faker->uuid();

        $result = $this->processor->redact(
            [$key => $this->faker->word(), 'userId' => $userId]
        );

        self::assertSame(self::REDACTED, $result[$key]);
        self::assertSame($userId, $result['userId']);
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
            'otp', 'authorization', 'Cookie', 'emailHash', 'email_hash', 'tokenHash',
        ] as $key) {
            yield $key => [$key];
        }
    }

    /**
     * @dataProvider harmlessKeyProvider
     */
    public function testKeepsNonSensitiveContextKey(string $key): void
    {
        $value = $this->faker->word();

        $result = $this->processor->redact([$key => $value]);

        self::assertSame($value, $result[$key]);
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
        [$id, $name, $safe] = [$this->faker->uuid(), $this->faker->name(), $this->faker->word()];

        $result = $this->processor->redact([
            'user' => [
                'id' => $id,
                'profile' => ['Email' => $this->faker->email(), 'name' => $name],
            ],
            'list' => [['token' => $this->faker->sha1()], ['safe' => $safe]],
        ]);

        self::assertSame(
            [
                'user' => ['id' => $id, 'profile' => ['Email' => self::REDACTED, 'name' => $name]],
                'list' => [['token' => self::REDACTED], ['safe' => $safe]],
            ],
            $result
        );
    }

    public function testRedactsWholeValueOfSensitiveKeyEvenWhenArray(): void
    {
        $result = $this->processor->redact(
            ['recovery_codes' => [$this->faker->word(), $this->faker->word()]]
        );

        self::assertSame(self::REDACTED, $result['recovery_codes']);
    }

    public function testReducesAThrowableToItsClassFileAndLine(): void
    {
        $exception = new \RuntimeException($this->faker->email());
        $expected = [
            'class' => \RuntimeException::class,
            'file' => $exception->getFile(),
            'line' => $exception->getLine(),
        ];

        $result = $this->processor->redact(['exception' => $exception]);

        self::assertSame($expected, $result['exception']);
    }

    public function testReplacesAJsonSerializableObjectWithItsRedactedForm(): void
    {
        $id = $this->faker->uuid();
        $email = $this->faker->email();
        $token = $this->faker->sha1();
        $object = $this->serializable(
            ['id' => $id, 'email' => $email, 'nested' => ['token' => $token]]
        );

        $result = $this->processor->redact(['user' => $object]);

        self::assertSame(
            ['id' => $id, 'email' => self::REDACTED, 'nested' => ['token' => self::REDACTED]],
            $result['user']
        );
    }

    public function testWrapsAScalarJsonSerializableValue(): void
    {
        $plain = $this->faker->word();
        $object = new class($plain) implements \JsonSerializable {
            public function __construct(private readonly string $plain)
            {
            }

            #[\Override]
            public function jsonSerialize(): string
            {
                return $this->plain;
            }
        };

        $result = $this->processor->redact(['value' => $object]);

        self::assertSame(['value' => $plain], $result['value']);
    }

    public function testReplacesAnyOtherObjectWithItsClassName(): void
    {
        $object = new \ArrayObject(['email' => $this->faker->email()]);

        $result = $this->processor->redact(['payload' => $object]);

        self::assertSame(\ArrayObject::class, $result['payload']);
    }

    public function testScrubsAStringableObjectAndKeepsDateTimes(): void
    {
        $email = $this->faker->email();
        $date = new \DateTimeImmutable();

        $result = $this->processor->redact(
            ['s' => $this->stringable('mail ' . $email . ' now'), 'at' => $date]
        );

        self::assertSame('mail [REDACTED_EMAIL] now', $result['s']);
        self::assertSame($date, $result['at']);
    }

    public function testReplacesAThrowingStringableWithItsClassName(): void
    {
        $object = new class() implements \Stringable {
            #[\Override]
            public function __toString(): string
            {
                throw new \RuntimeException('boom');
            }
        };

        $result = $this->processor->redact(['s' => $object]);

        self::assertSame($object::class, $result['s']);
    }

    public function testScrubsStringsFromAJsonSerializableObject(): void
    {
        $object = new class($this->faker->email()) implements \JsonSerializable {
            public function __construct(private readonly string $email)
            {
            }

            #[\Override]
            public function jsonSerialize(): string
            {
                return 'contact ' . $this->email . ' now';
            }
        };

        $result = $this->processor->redact(['value' => $object]);

        self::assertSame(['value' => 'contact [REDACTED_EMAIL] now'], $result['value']);
    }

    public function testKeepsAResourceValueAsIs(): void
    {
        $resource = fopen('php://memory', 'r');
        self::assertIsResource($resource);

        $result = $this->processor->redact(['stream' => $resource]);
        fclose($resource);

        self::assertSame($resource, $result['stream']);
    }

    public function testHandlesIntegerKeysAndScalarValues(): void
    {
        $data = [
            0 => $this->faker->word(),
            1 => [$this->faker->word(), $this->faker->randomNumber()],
            'n' => $this->faker->randomNumber(),
            'z' => null,
        ];

        self::assertSame($data, $this->processor->redact($data));
    }

    public function testReplacesAThrowingJsonSerializableWithItsClassName(): void
    {
        $object = new class() implements \JsonSerializable {
            #[\Override]
            public function jsonSerialize(): never
            {
                throw new \RuntimeException('boom');
            }
        };

        $result = $this->processor->redact(['s' => $object]);

        self::assertSame($object::class, $result['s']);
    }

    private function stringable(string $text): \Stringable
    {
        return new class($text) implements \Stringable {
            public function __construct(private readonly string $text)
            {
            }

            #[\Override]
            public function __toString(): string
            {
                return $this->text;
            }
        };
    }

    /**
     * @param array<string, string|array<string, string>> $payload
     */
    private function serializable(array $payload): \JsonSerializable
    {
        return new class($payload) implements \JsonSerializable {
            /**
             * @param array<string, string|array<string, string>> $payload
             */
            public function __construct(private readonly array $payload)
            {
            }

            /**
             * @return array<string, string|array<string, string>>
             */
            #[\Override]
            public function jsonSerialize(): array
            {
                return $this->payload;
            }
        };
    }
}
