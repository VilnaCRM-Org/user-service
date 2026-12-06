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
        $expiresAt = new DateTimeImmutable('2026-12-08T10:00:00Z');

        $token = $this->faker->uuid();

        $message = new ProcessedMessage($id, ProcessedMessage::STATUS_DONE, $token, $expiresAt);

        self::assertSame($id, $message->getId());
        self::assertSame('done', $message->getStatus());
        self::assertSame($token, $message->getToken());
        self::assertSame($expiresAt, $message->getExpiresAt());
        self::assertSame('processing', ProcessedMessage::STATUS_PROCESSING);
    }
}
