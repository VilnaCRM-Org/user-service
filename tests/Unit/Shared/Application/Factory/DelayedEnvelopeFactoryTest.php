<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Factory;

use App\Shared\Application\Factory\DelayedEnvelopeFactory;
use App\Tests\Unit\UnitTestCase;
use stdClass;
use Symfony\Component\Messenger\Stamp\DelayStamp;
use Symfony\Component\Messenger\Stamp\RedeliveryStamp;

final class DelayedEnvelopeFactoryTest extends UnitTestCase
{
    public function testDelaysTheMessageByTheLeaseInMilliseconds(): void
    {
        $message = new stdClass();

        $envelope = (new DelayedEnvelopeFactory(300))->create($message);

        self::assertSame($message, $envelope->getMessage());
        self::assertSame(300000, $envelope->last(DelayStamp::class)?->getDelay());
        self::assertCount(1, $envelope->all(DelayStamp::class));
    }

    public function testKeepsTheGivenStamps(): void
    {
        $stamp = new RedeliveryStamp(2);

        $envelope = (new DelayedEnvelopeFactory(60))->create(new stdClass(), $stamp);

        self::assertSame([$stamp], $envelope->all(RedeliveryStamp::class));
        self::assertSame(60000, $envelope->last(DelayStamp::class)?->getDelay());
    }
}
