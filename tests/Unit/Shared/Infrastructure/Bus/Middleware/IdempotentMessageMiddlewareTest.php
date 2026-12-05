<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Middleware;

use App\Shared\Infrastructure\Bus\Middleware\IdempotentMessageMiddleware;
use App\Shared\Infrastructure\Bus\Stamp\IdempotencyStamp;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\CountingTerminalMiddleware;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\IdempotentTestMessage;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\InMemoryProcessedMessageRepository;
use App\Tests\Unit\UnitTestCase;
use Psr\Log\LoggerInterface;
use RuntimeException;
use stdClass;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\MessageBus;
use Symfony\Component\Messenger\Stamp\ReceivedStamp;
use Symfony\Component\Uid\Factory\UuidFactory;

final class IdempotentMessageMiddlewareTest extends UnitTestCase
{
    private LoggerInterface $logger;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->logger = $this->createMock(LoggerInterface::class);
    }

    public function testRedeliveredMessageWithKeyHasOneSideEffect(): void
    {
        $repository = new InMemoryProcessedMessageRepository();
        $terminal = new CountingTerminalMiddleware();
        $bus = $this->bus($repository, $terminal);
        $message = new IdempotentTestMessage($this->faker->uuid());

        $this->logger->expects($this->once())
            ->method('info')
            ->with(
                'Skipped a redelivered message that was already processed',
                [
                    'message_type' => IdempotentTestMessage::class,
                    'message_id' => $message->idempotencyKey(),
                ]
            );

        $bus->dispatch(new Envelope($message, [new ReceivedStamp('async')]));
        $bus->dispatch(new Envelope($message, [new ReceivedStamp('async')]));

        self::assertSame(1, $terminal->handledCount());
        self::assertSame(1, $repository->count());
        self::assertTrue(
            $repository->hasProcessed($message::class, $message->idempotencyKey())
        );
    }

    public function testRedeliveredMessageWithStampHasOneSideEffect(): void
    {
        $repository = new InMemoryProcessedMessageRepository();
        $terminal = new CountingTerminalMiddleware();
        $bus = $this->bus($repository, $terminal);
        $stamp = new IdempotencyStamp($this->faker->uuid());

        $bus->dispatch(new Envelope(new stdClass(), [$stamp, new ReceivedStamp('async')]));
        $bus->dispatch(new Envelope(new stdClass(), [$stamp, new ReceivedStamp('async')]));

        self::assertSame(1, $terminal->handledCount());
        self::assertTrue($repository->hasProcessed(stdClass::class, $stamp->key));
    }

    public function testReceivedMessageWithoutKeyIsAlwaysHandled(): void
    {
        $repository = new InMemoryProcessedMessageRepository();
        $terminal = new CountingTerminalMiddleware();
        $bus = $this->bus($repository, $terminal);

        $bus->dispatch(new Envelope(new stdClass(), [new ReceivedStamp('async')]));
        $bus->dispatch(new Envelope(new stdClass(), [new ReceivedStamp('async')]));

        self::assertSame(2, $terminal->handledCount());
        self::assertSame(0, $repository->count());
    }

    public function testFailedMessageIsNotRecordedAndIsHandledAgain(): void
    {
        $repository = new InMemoryProcessedMessageRepository();
        $terminal = (new CountingTerminalMiddleware())->failing();
        $bus = $this->bus($repository, $terminal);
        $envelope = new Envelope(
            new IdempotentTestMessage($this->faker->uuid()),
            [new ReceivedStamp('async')]
        );

        for ($attempt = 0; $attempt < 2; ++$attempt) {
            try {
                $bus->dispatch($envelope);
                self::fail('The handler failure must propagate.');
            } catch (RuntimeException) {
                self::assertSame(0, $repository->count());
            }
        }

        self::assertSame(2, $terminal->handledCount());
    }

    public function testPendingBatchMessageIsNotRecordedByTheMiddleware(): void
    {
        $repository = new InMemoryProcessedMessageRepository();
        $terminal = (new CountingTerminalMiddleware())->leavingPending();
        $bus = $this->bus($repository, $terminal);

        $bus->dispatch(new Envelope(
            new IdempotentTestMessage($this->faker->uuid()),
            [new ReceivedStamp('async')]
        ));

        self::assertSame(1, $terminal->handledCount());
        self::assertSame(0, $repository->count());
    }

    public function testRecordingFailureIsLoggedAndDoesNotFailTheMessage(): void
    {
        $repository = new InMemoryProcessedMessageRepository();
        $repository->failOnMark();
        $terminal = new CountingTerminalMiddleware();
        $bus = $this->bus($repository, $terminal);
        $messageId = $this->faker->uuid();

        $this->logger->expects($this->once())
            ->method('warning')
            ->with(
                'Failed to record a processed message',
                [
                    'message_type' => IdempotentTestMessage::class,
                    'message_id' => $messageId,
                    'error' => 'mongo is down',
                    'exception_class' => RuntimeException::class,
                ]
            );

        $result = $bus->dispatch(new Envelope(
            new IdempotentTestMessage($messageId),
            [new ReceivedStamp('async')]
        ));

        self::assertSame(1, $terminal->handledCount());
        self::assertNotNull($result->last(ReceivedStamp::class));
    }

    public function testDispatchedMessageWithoutKeyGetsAStableStamp(): void
    {
        $terminal = new CountingTerminalMiddleware();
        $bus = $this->bus(new InMemoryProcessedMessageRepository(), $terminal);

        $bus->dispatch(new Envelope(new stdClass()));

        $stamp = $terminal->firstSeen()->last(IdempotencyStamp::class);
        self::assertInstanceOf(IdempotencyStamp::class, $stamp);
        self::assertMatchesRegularExpression('/^[0-9a-f-]{36}$/', $stamp->key);
    }

    public function testDispatchedMessageKeepsItsExistingStamp(): void
    {
        $terminal = new CountingTerminalMiddleware();
        $bus = $this->bus(new InMemoryProcessedMessageRepository(), $terminal);
        $stamp = new IdempotencyStamp($this->faker->uuid());

        $bus->dispatch(new Envelope(new stdClass(), [$stamp]));

        self::assertSame([$stamp], $terminal->firstSeen()->all(IdempotencyStamp::class));
    }

    public function testDispatchedMessageWithKeyGetsNoStamp(): void
    {
        $terminal = new CountingTerminalMiddleware();
        $bus = $this->bus(new InMemoryProcessedMessageRepository(), $terminal);

        $bus->dispatch(new Envelope(new IdempotentTestMessage($this->faker->uuid())));

        self::assertNull($terminal->firstSeen()->last(IdempotencyStamp::class));
    }

    private function bus(
        InMemoryProcessedMessageRepository $repository,
        CountingTerminalMiddleware $terminal
    ): MessageBus {
        return new MessageBus([
            new IdempotentMessageMiddleware($repository, new UuidFactory(), $this->logger),
            $terminal,
        ]);
    }
}
