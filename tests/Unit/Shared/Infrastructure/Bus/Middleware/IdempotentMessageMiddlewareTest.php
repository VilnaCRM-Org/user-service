<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Middleware;

use App\Shared\Application\Bus\Guard\IdempotentMessageGuard;
use App\Shared\Domain\ValueObject\ClaimResult;
use App\Shared\Infrastructure\Bus\Middleware\IdempotentMessageMiddleware;
use App\Shared\Infrastructure\Bus\Stamp\IdempotencyStamp;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\CountingTerminalMiddleware;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\IdempotentTestMessage;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\InMemoryProcessedMessageRepository;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\SelfGuardedTestMessage;
use App\Tests\Unit\UnitTestCase;
use Psr\Log\NullLogger;
use RuntimeException;
use stdClass;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Exception\RecoverableMessageHandlingException;
use Symfony\Component\Messenger\MessageBus;
use Symfony\Component\Messenger\Stamp\ReceivedStamp;
use Symfony\Component\Uid\Factory\UuidFactory;

final class IdempotentMessageMiddlewareTest extends UnitTestCase
{
    private InMemoryProcessedMessageRepository $repository;
    private CountingTerminalMiddleware $terminal;
    private MessageBus $bus;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->repository = new InMemoryProcessedMessageRepository();
        $this->terminal = new CountingTerminalMiddleware();
        $this->bus = new MessageBus([
            new IdempotentMessageMiddleware(
                new IdempotentMessageGuard($this->repository, new NullLogger()),
                new UuidFactory()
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

    public function testMessageHeldByAnotherWorkerIsRetriedLater(): void
    {
        $message = new IdempotentTestMessage($this->faker->uuid());
        self::assertSame(
            ClaimResult::Claimed,
            $this->repository->claim($message::class, $message->idempotencyKey())->result
        );

        $this->expectException(RecoverableMessageHandlingException::class);

        try {
            $this->redeliver($message, 1);
        } finally {
            self::assertSame(0, $this->terminal->handledCount());
        }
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

    private function redeliver(object $message, int $times): void
    {
        for ($delivery = 0; $delivery < $times; ++$delivery) {
            $this->bus->dispatch(new Envelope($message, [new ReceivedStamp('async')]));
        }
    }
}
