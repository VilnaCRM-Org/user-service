<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Event\Kafka;

use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaNotDeliveredException;
use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaNotFlushedException;
use App\Shared\Infrastructure\Bus\Event\Kafka\KafkaPublishException;
use App\Tests\Unit\UnitTestCase;

final class KafkaPublishExceptionsTest extends UnitTestCase
{
    public function testNotFlushedNamesTheEnvelopeAndTheErrorCode(): void
    {
        $exception = new KafkaNotFlushedException('envelope-id', -185);

        self::assertInstanceOf(KafkaPublishException::class, $exception);
        self::assertSame(
            'Kafka did not acknowledge envelope envelope-id in time (rdkafka error -185).',
            $exception->getMessage()
        );
    }

    public function testNotDeliveredNamesTheEnvelopeAndTheReason(): void
    {
        $exception = new KafkaNotDeliveredException(
            'envelope-id',
            'Local: Message timed out'
        );

        self::assertInstanceOf(KafkaPublishException::class, $exception);
        self::assertSame(
            'Kafka refused envelope envelope-id: Local: Message timed out.',
            $exception->getMessage()
        );
    }
}
