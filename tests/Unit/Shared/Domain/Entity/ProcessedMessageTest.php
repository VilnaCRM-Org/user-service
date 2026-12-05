<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Domain\Entity;

use App\Shared\Domain\Entity\ProcessedMessage;
use App\Tests\Unit\UnitTestCase;
use DateTimeImmutable;

final class ProcessedMessageTest extends UnitTestCase
{
    public function testExposesItsState(): void
    {
        $id = $this->faker->uuid();
        $processedAt = new DateTimeImmutable('2026-12-01T10:00:00Z');
        $expiresAt = new DateTimeImmutable('2026-12-08T10:00:00Z');

        $message = new ProcessedMessage($id, $processedAt, $expiresAt);

        self::assertSame($id, $message->getId());
        self::assertSame($processedAt, $message->getProcessedAt());
        self::assertSame($expiresAt, $message->getExpiresAt());
    }
}
