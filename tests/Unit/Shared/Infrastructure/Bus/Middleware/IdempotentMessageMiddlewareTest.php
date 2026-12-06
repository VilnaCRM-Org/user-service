<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Middleware;

use App\Shared\Application\Bus\Guard\IdempotentMessageGuard;
use App\Shared\Application\Factory\DelayedEnvelopeFactory;
use App\Shared\Domain\ValueObject\ClaimResult;
use App\Shared\Infrastructure\Bus\Middleware\IdempotentMessageMiddleware;
use App\Shared\Infrastructure\Bus\Stamp\IdempotencyStamp;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\CountingTerminalMiddleware;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\IdempotentTestMessage;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\InMemoryProcessedMessageRepository;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\SelfGuardedTestMessage;
use App\Tests\Unit\UnitTestCase;
use ArrayObject;
use PHPUnit\Framework\MockObject\MockObject;
use Psr\Log\NullLogger;
use ReflectionClass;
use RuntimeException;
use stdClass;
use Symfony\Component\DependencyInjection\Attribute\Autowire;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\MessageBus;
use Symfony\Component\Messenger\MessageBusInterface;
use Symfony\Component\Messenger\Stamp\DelayStamp;
use Symfony\Component\Messenger\Stamp\HandledStamp;
use Symfony\Component\Messenger\Stamp\HandlerArgumentsStamp;
use Symfony\Component\Messenger\Stamp\ReceivedStamp;
use Symfony\Component\Messenger\Stamp\RedeliveryStamp;
use Symfony\Component\Messenger\Stamp\TransportMessageIdStamp;
use Symfony\Component\Uid\Factory\UuidFactory;

final class IdempotentMessageMiddlewareTest extends UnitTestCase
{
    private const LEASE_SECONDS = 300;

    private InMemoryProcessedMessageRepository $repository;
    private CountingTerminalMiddleware $terminal;
    private MessageBus $bus;
    private MessageBusInterface&MockObject $rescheduleBus;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->repository = new InMemoryProcessedMessageRepository();
        $this->terminal = new CountingTerminalMiddleware();
        $this->rescheduleBus = $this->createMock(MessageBusInterface::class);
        $this->bus = new MessageBus([
            new IdempotentMessageMiddleware(
                new IdempotentMessageGuard($this->repository, new NullLogger()),
                new UuidFactory(),
                $this->rescheduleBus,
                new DelayedEnvelopeFactory(self::LEASE_SECONDS)
            ),
            $this->terminal,
        ]);
    }

    public function testRedeliveredMessageWithKeyHasOneSideEffect(): void
    {
        $message = new IdempotentTestMessage($this->faker->uuid());

        $this->redeliver($message, 2);

        self::assertSame(1, $this->terminal->handledCount());
        self::assertTrue(
            $this->repository->isDone($message::class, $message->idempotencyKey())
        );
    }

    public function testDispatchedEnvelopeKeepsItsStampWhenRedelivered(): void
    {
        $this->bus->dispatch(new Envelope(new stdClass()));
        $dispatched = $this->terminal->firstSeen();
        $stamp = $dispatched->last(IdempotencyStamp::class);

        $this->bus->dispatch($dispatched->with(new ReceivedStamp('async')));
        $this->bus->dispatch($dispatched->with(new ReceivedStamp('async')));

        self::assertInstanceOf(IdempotencyStamp::class, $stamp);
        self::assertSame(2, $this->terminal->handledCount());
        self::assertTrue($this->repository->isDone(stdClass::class, $stamp->key));
    }

    public function testReceivedMessageWithoutKeyIsAlwaysHandled(): void
    {
        $this->redeliver(new stdClass(), 2);

        self::assertSame(2, $this->terminal->handledCount());
        self::assertSame(0, $this->repository->claimCount());
    }

    public function testMessageHeldByAnotherWorkerIsRescheduledAndAcknowledged(): void
    {
        $message = new IdempotentTestMessage($this->faker->uuid());
        $this->holdByAnotherWorker($message);
        $dispatched = $this->captureRescheduled();

        $result = $this->bus->dispatch(
            new Envelope($message, [new ReceivedStamp('async')])
        );

        self::assertSame(0, $this->terminal->handledCount());
        self::assertSame($message, $result->getMessage());
        self::assertCount(1, $dispatched);
        self::assertSame($message, $dispatched[0]->getMessage());
        self::assertSame([], $dispatched[0]->all(ReceivedStamp::class));
        $this->assertDelayedByTheLease($dispatched[0]);
    }

    public function testRescheduledMessageKeepsItsKeyAndRetryCountAndDropsTheRest(): void
    {
        $stamp = new IdempotencyStamp($this->faker->uuid());
        $redelivery = new RedeliveryStamp(2);
        $this->repository->claim(stdClass::class, $stamp->key);
        $dispatched = $this->captureRescheduled();

        $this->bus->dispatch(new Envelope(new stdClass(), [
            new ReceivedStamp('async'),
            new TransportMessageIdStamp('1'),
            new HandledStamp('result', 'handler'),
            new DelayStamp(10),
            $stamp,
            $redelivery,
        ]));

        self::assertCount(1, $dispatched);
        self::assertSame([$stamp], $dispatched[0]->all(IdempotencyStamp::class));
        self::assertSame([$redelivery], $dispatched[0]->all(RedeliveryStamp::class));
        self::assertSame([], $dispatched[0]->all(TransportMessageIdStamp::class));
        self::assertSame([], $dispatched[0]->all(HandledStamp::class));
        self::assertCount(1, $dispatched[0]->all(DelayStamp::class));
        $this->assertDelayedByTheLease($dispatched[0]);
    }

    public function testFailedMessageIsReleasedAndHandledAgain(): void
    {
        $this->terminal->failing();
        $message = new IdempotentTestMessage($this->faker->uuid());

        for ($attempt = 0; $attempt < 2; ++$attempt) {
            try {
                $this->redeliver($message, 1);
                self::fail('The handler failure must propagate.');
            } catch (RuntimeException) {
                self::assertFalse(
                    $this->repository->isClaimed($message::class, $message->idempotencyKey())
                );
            }
        }

        self::assertSame(2, $this->terminal->handledCount());
    }

    public function testSelfGuardedMessagePassesThroughUntouched(): void
    {
        $message = new SelfGuardedTestMessage();

        $this->bus->dispatch(new Envelope($message));
        $this->redeliver($message, 2);

        self::assertSame(3, $this->terminal->handledCount());
        self::assertSame(0, $this->repository->claimCount());
        self::assertNull($this->terminal->firstSeen()->last(IdempotencyStamp::class));
    }

    public function testReceivedSelfGuardedMessageGetsItsRedeliveryAsAHandlerArgument(): void
    {
        $redelivery = new RedeliveryStamp(2);

        $this->bus->dispatch(new Envelope(new SelfGuardedTestMessage(), [
            new ReceivedStamp('async'),
            $redelivery,
        ]));

        $stamps = $this->terminal->firstSeen()->all(HandlerArgumentsStamp::class);
        self::assertCount(1, $stamps);
        self::assertSame([$redelivery], $stamps[0]->getAdditionalArguments());
    }

    public function testReceivedSelfGuardedMessageWithoutRedeliveryGetsNoHandlerArgument(): void
    {
        $this->bus->dispatch(new Envelope(
            new SelfGuardedTestMessage(),
            [new ReceivedStamp('async')]
        ));

        self::assertSame([], $this->terminal->firstSeen()->all(HandlerArgumentsStamp::class));
    }

    public function testDispatchedSelfGuardedMessageGetsNoHandlerArgument(): void
    {
        $this->bus->dispatch(new Envelope(
            new SelfGuardedTestMessage(),
            [new RedeliveryStamp(1)]
        ));

        self::assertSame([], $this->terminal->firstSeen()->all(HandlerArgumentsStamp::class));
    }

    public function testDispatchedMessageWithoutKeyGetsAUuidStamp(): void
    {
        $this->bus->dispatch(new Envelope(new stdClass()));

        $stamp = $this->terminal->firstSeen()->last(IdempotencyStamp::class);
        self::assertInstanceOf(IdempotencyStamp::class, $stamp);
        self::assertMatchesRegularExpression('/^[0-9a-f-]{36}$/', $stamp->key);
    }

    public function testDispatchedMessageKeepsItsExistingStamp(): void
    {
        $stamp = new IdempotencyStamp($this->faker->uuid());

        $this->bus->dispatch(new Envelope(new stdClass(), [$stamp]));

        self::assertSame([$stamp], $this->terminal->firstSeen()->all(IdempotencyStamp::class));
    }

    public function testDispatchedMessageWithKeyGetsNoStamp(): void
    {
        $this->bus->dispatch(new Envelope(new IdempotentTestMessage($this->faker->uuid())));

        self::assertNull($this->terminal->firstSeen()->last(IdempotencyStamp::class));
    }

    public function testTheRescheduleBusIsLazyBecauseTheMiddlewareIsPartOfIt(): void
    {
        $parameter = (new ReflectionClass(IdempotentMessageMiddleware::class))
            ->getConstructor()
            ?->getParameters()[2];
        $attributes = $parameter?->getAttributes(Autowire::class) ?? [];

        self::assertCount(1, $attributes);
        self::assertSame('bus', $parameter?->getName());
        self::assertTrue($attributes[0]->newInstance()->lazy);
    }

    private function holdByAnotherWorker(IdempotentTestMessage $message): void
    {
        self::assertSame(
            ClaimResult::Claimed,
            $this->repository->claim($message::class, $message->idempotencyKey())->result
        );
    }

    private function captureRescheduled(): ArrayObject
    {
        $dispatched = new ArrayObject();
        $this->rescheduleBus->method('dispatch')->willReturnCallback(
            static function (Envelope $envelope) use ($dispatched): Envelope {
                $dispatched->append($envelope);

                return $envelope;
            }
        );

        return $dispatched;
    }

    private function assertDelayedByTheLease(Envelope $envelope): void
    {
        $delay = $envelope->last(DelayStamp::class);

        self::assertInstanceOf(DelayStamp::class, $delay);
        self::assertSame(self::LEASE_SECONDS * 1000, $delay->getDelay());
    }

    private function redeliver(object $message, int $times): void
    {
        for ($delivery = 0; $delivery < $times; ++$delivery) {
            $this->bus->dispatch(new Envelope($message, [new ReceivedStamp('async')]));
        }
    }
}
