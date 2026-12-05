<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Observability\Decorator;

use App\Shared\Infrastructure\Observability\Decorator\SensitiveDataRedactingLogger;
use App\Shared\Infrastructure\Observability\Processor\KeyDeduplicator;
use App\Shared\Infrastructure\Observability\Processor\ObjectReducer;
use App\Shared\Infrastructure\Observability\Processor\SensitiveDataRedactionProcessor;
use App\Tests\Unit\UnitTestCase;
use Psr\Log\LoggerInterface;
use Psr\Log\LogLevel;

final class SensitiveDataRedactingLoggerTest extends UnitTestCase
{
    public function testPassesScrubbedMessageAndRedactedContextToTheInnerLogger(): void
    {
        $userId = $this->faker->uuid();
        $inner = $this->createMock(LoggerInterface::class);
        $inner->expects($this->once())->method('log')->with(
            LogLevel::ERROR,
            'failed for [REDACTED_EMAIL]',
            ['userId' => $userId, 'password' => '[REDACTED]']
        );

        $this->logger($inner)->log(
            LogLevel::ERROR,
            'failed for ' . $this->faker->email(),
            ['userId' => $userId, 'password' => $this->faker->password()]
        );
    }

    public function testConvenienceMethodsAreRedactedToo(): void
    {
        $inner = $this->createMock(LoggerInterface::class);
        $inner->expects($this->once())->method('log')->with(
            LogLevel::WARNING,
            'note',
            ['detail' => 'sent to [REDACTED_EMAIL]']
        );

        $this->logger($inner)->warning(
            'note',
            ['detail' => 'sent to ' . $this->faker->email()]
        );
    }

    public function testCastsAStringableMessageToAScrubbedString(): void
    {
        $message = new class($this->faker->email()) implements \Stringable {
            public function __construct(private readonly string $email)
            {
            }

            #[\Override]
            public function __toString(): string
            {
                return 'mail ' . $this->email;
            }
        };
        $inner = $this->createMock(LoggerInterface::class);
        $inner->expects($this->once())->method('log')
            ->with(LogLevel::INFO, 'mail [REDACTED_EMAIL]', []);

        $this->logger($inner)->info($message);
    }

    private function logger(LoggerInterface $inner): SensitiveDataRedactingLogger
    {
        $processor = new SensitiveDataRedactionProcessor(
            new ObjectReducer(),
            new KeyDeduplicator()
        );

        return new SensitiveDataRedactingLogger($inner, $processor);
    }
}
