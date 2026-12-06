<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Bus\Guard;

use App\Shared\Application\Bus\Guard\BusyMessageRescheduler;
use App\Shared\Application\Factory\DelayedEnvelopeFactory;
use App\Tests\Unit\UnitTestCase;
use ArrayObject;
use PHPUnit\Framework\MockObject\MockObject;
use ReflectionClass;
use stdClass;
use Symfony\Component\DependencyInjection\Attribute\Autowire;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\MessageBusInterface;
use Symfony\Component\Messenger\Stamp\DelayStamp;
use Symfony\Component\Messenger\Stamp\RedeliveryStamp;
use Symfony\Component\Messenger\Stamp\TransportNamesStamp;

final class BusyMessageReschedulerTest extends UnitTestCase
{
    private const LEASE_SECONDS = 300;

    private MessageBusInterface&MockObject $bus;
    private BusyMessageRescheduler $rescheduler;
    private ArrayObject $dispatched;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->bus = $this->createMock(MessageBusInterface::class);
        $this->dispatched = new ArrayObject();
        $this->bus->method('dispatch')->willReturnCallback(
            function (Envelope $envelope): Envelope {
                $this->dispatched->append($envelope);

                return $envelope;
            }
        );
        $this->rescheduler = new BusyMessageRescheduler(
            $this->bus,
            new DelayedEnvelopeFactory(self::LEASE_SECONDS)
        );
    }

    public function testRescheduleDelaysTheMessageByTheLease(): void
    {
        $message = new stdClass();

        $this->rescheduler->reschedule($message);

        self::assertCount(1, $this->dispatched);
        self::assertSame($message, $this->dispatched[0]->getMessage());
        self::assertCount(1, $this->dispatched[0]->all());
        $delay = $this->dispatched[0]->last(DelayStamp::class);
        self::assertInstanceOf(DelayStamp::class, $delay);
        self::assertSame(self::LEASE_SECONDS * 1000, $delay->getDelay());
    }

    public function testARememberedRedeliveryIsKept(): void
    {
        $message = new stdClass();
        $redelivery = new RedeliveryStamp(2);

        $this->rescheduler->remember($message, $redelivery);
        $this->rescheduler->reschedule($message);

        self::assertSame([$redelivery], $this->dispatched[0]->all(RedeliveryStamp::class));
        self::assertCount(2, $this->dispatched[0]->all());
    }

    public function testARememberedRedeliveryIsAddedToTheGivenStamps(): void
    {
        $message = new stdClass();
        $redelivery = new RedeliveryStamp(1);
        $other = new TransportNamesStamp(['async']);

        $this->rescheduler->remember($message, $redelivery);
        $this->rescheduler->reschedule($message, $other);

        self::assertSame([$other], $this->dispatched[0]->all(TransportNamesStamp::class));
        self::assertSame([$redelivery], $this->dispatched[0]->all(RedeliveryStamp::class));
        self::assertCount(3, $this->dispatched[0]->all());
    }

    public function testAGivenRedeliveryWinsOverTheRememberedOne(): void
    {
        $message = new stdClass();
        $given = new RedeliveryStamp(3);

        $this->rescheduler->remember($message, new RedeliveryStamp(1));
        $this->rescheduler->reschedule($message, $given);

        self::assertSame([$given], $this->dispatched[0]->all(RedeliveryStamp::class));
        self::assertCount(2, $this->dispatched[0]->all());
    }

    public function testNothingIsAddedWhenNothingWasRemembered(): void
    {
        $this->rescheduler->remember(new stdClass(), new RedeliveryStamp(1));
        $this->rescheduler->reschedule(new stdClass());

        self::assertSame([], $this->dispatched[0]->all(RedeliveryStamp::class));
    }

    public function testTheRememberedRedeliveryIsForgottenAfterTheReschedule(): void
    {
        $message = new stdClass();

        $this->rescheduler->remember($message, new RedeliveryStamp(1));
        $this->rescheduler->reschedule($message);
        $this->rescheduler->reschedule($message);

        self::assertCount(2, $this->dispatched);
        self::assertSame([], $this->dispatched[1]->all(RedeliveryStamp::class));
    }

    public function testTheBusIsLazyBecauseTheMiddlewareIsPartOfIt(): void
    {
        $parameter = (new ReflectionClass(BusyMessageRescheduler::class))
            ->getConstructor()
            ?->getParameters()[0];
        $attributes = $parameter?->getAttributes(Autowire::class) ?? [];

        self::assertCount(1, $attributes);
        self::assertSame('bus', $parameter?->getName());
        self::assertTrue($attributes[0]->newInstance()->lazy);
    }
}
