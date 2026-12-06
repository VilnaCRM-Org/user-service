<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\MessageHandler;

use App\Shared\Application\Bus\Guard\IdempotentMessageGuard;
use App\Shared\Application\Factory\DelayedEnvelopeFactory;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Domain\ValueObject\ClaimResult;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\InMemoryProcessedMessageRepository;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\UserRegisteredEventIdFactory;
use App\User\Application\Message\UserRegisteredMessage;
use App\User\Application\MessageHandler\UserRegisteredBatchMessageHandler;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Event\UserRegisteredEvent;
use App\User\Domain\Factory\Event\UserRegisteredEventFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use PHPUnit\Framework\MockObject\MockObject;
use Psr\Log\LoggerInterface;
use RuntimeException;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Handler\Acknowledger;
use Symfony\Component\Messenger\MessageBusInterface;
use Symfony\Component\Messenger\Stamp\DelayStamp;
use Symfony\Component\Messenger\Stamp\RedeliveryStamp;
use Symfony\Component\Uid\Factory\UuidFactory;

final class UserRegisteredBatchMessageHandlerTest extends UnitTestCase
{
    private const LEASE_SECONDS = 300;
    private const EXPECTED_EVENT_ID = '9e46e739-e156-5452-a99f-96b1d0b80c15';

    private UserRepositoryInterface&MockObject $userRepository;
    private EventBusInterface&MockObject $eventBus;
    private UserRegisteredEventFactoryInterface&MockObject $eventFactory;
    private InMemoryProcessedMessageRepository $processedMessages;
    private LoggerInterface&MockObject $logger;
    private MessageBusInterface&MockObject $bus;
    private UserRegisteredBatchMessageHandler $handler;
    private UserInterface&MockObject $user;
    private UserRegisteredMessage $message;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->eventBus = $this->createMock(EventBusInterface::class);
        $this->eventFactory = $this->createMock(UserRegisteredEventFactoryInterface::class);
        $this->processedMessages = new InMemoryProcessedMessageRepository();
        $this->logger = $this->createMock(LoggerInterface::class);
        $this->bus = $this->createMock(MessageBusInterface::class);
        $this->handler = new UserRegisteredBatchMessageHandler(
            $this->userRepository,
            $this->eventBus,
            $this->eventFactory,
            new IdempotentMessageGuard($this->processedMessages, $this->logger),
            $this->bus,
            new UserRegisteredEventIdFactory(new UuidFactory()),
            new DelayedEnvelopeFactory(self::LEASE_SECONDS)
        );
        $this->user = $this->createMock(UserInterface::class);
        $this->user->method('getId')->willReturn('0194a3b2-7c4d-7e5f-8a6b-1c2d3e4f5a6b');
        $this->message = new UserRegisteredMessage($this->user);
    }

    public function testProcessRegistersTheUserAndAcknowledges(): void
    {
        $this->expectOneRegistration();
        $ack = $this->acknowledger();

        $this->bus->expects($this->never())->method('dispatch');

        $this->invokeProcess([[$this->message, $ack]]);

        self::assertSame($this->user, $ack->getResult());
        self::assertTrue($this->isDone());
    }

    public function testRedeliveredMessageHasOneSideEffect(): void
    {
        $this->expectOneRegistration();
        $first = $this->acknowledger();
        $second = $this->acknowledger();

        $this->invokeProcess([[$this->message, $first], [$this->message, $second]]);

        self::assertSame($this->user, $first->getResult());
        self::assertNull($first->getError());
        self::assertSame($this->user, $second->getResult());
        self::assertNull($second->getError());
    }

    public function testAFailureNacksAndReleasesTheClaimForARetry(): void
    {
        $error = new RuntimeException('mongo is down');
        $this->userRepository->method('save')->willThrowException($error);
        $ack = $this->acknowledger();

        $this->invokeProcess([[$this->message, $ack]]);

        self::assertSame($error, $ack->getError());
        self::assertFalse($this->processedMessages->isClaimed(
            UserRegisteredMessage::class,
            $this->message->idempotencyKey()
        ));
    }

    public function testAMessageHeldByAnotherWorkerIsRescheduledAndAcknowledged(): void
    {
        self::assertSame(ClaimResult::Claimed, $this->processedMessages->claim(
            UserRegisteredMessage::class,
            $this->message->idempotencyKey()
        )->result);
        $this->userRepository->expects($this->never())->method('save');
        $this->bus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback(function (Envelope $envelope): bool {
                $delay = $envelope->last(DelayStamp::class);

                return $envelope->getMessage() === $this->message
                    && $delay instanceof DelayStamp
                    && $delay->getDelay() === self::LEASE_SECONDS * 1000
                    && count($envelope->all()) === 1;
            }))
            ->willReturnArgument(0);
        $ack = $this->acknowledger();

        $this->invokeProcess([[$this->message, $ack]]);

        self::assertSame($this->user, $ack->getResult());
        self::assertNull($ack->getError());
    }

    public function testARescheduledMessageKeepsItsRetryCount(): void
    {
        $this->holdByAnotherWorker();
        $redelivery = new RedeliveryStamp(2);
        $dispatched = $this->captureRescheduled();

        $this->handler->__invoke($this->message, $this->acknowledger(), $redelivery);
        $this->handler->flush(true);

        self::assertCount(1, $dispatched);
        self::assertSame([$redelivery], $dispatched[0]->all(RedeliveryStamp::class));
        self::assertCount(2, $dispatched[0]->all());
    }

    public function testARescheduledMessageWithoutRetriesCarriesNoRedeliveryStamp(): void
    {
        $this->holdByAnotherWorker();
        $dispatched = $this->captureRescheduled();

        $this->handler->__invoke($this->message, $this->acknowledger());
        $this->handler->flush(true);

        self::assertCount(1, $dispatched);
        self::assertSame([], $dispatched[0]->all(RedeliveryStamp::class));
        self::assertCount(1, $dispatched[0]->all());
    }

    public function testTheRetryCountDoesNotLeakIntoALaterJobOfTheSameMessage(): void
    {
        $this->holdByAnotherWorker();
        $dispatched = $this->captureRescheduled();

        $this->handler->__invoke(
            $this->message,
            $this->acknowledger(),
            new RedeliveryStamp(1)
        );
        $this->handler->flush(true);
        $this->handler->__invoke($this->message, $this->acknowledger());
        $this->handler->flush(true);

        self::assertCount(2, $dispatched);
        self::assertSame([], $dispatched[1]->all(RedeliveryStamp::class));
    }

    public function testAFailedRescheduleNacksTheMessage(): void
    {
        $this->processedMessages->claim(
            UserRegisteredMessage::class,
            $this->message->idempotencyKey()
        );
        $error = new RuntimeException('transport is down');
        $this->bus->method('dispatch')->willThrowException($error);
        $ack = $this->acknowledger();

        $this->invokeProcess([[$this->message, $ack]]);

        self::assertSame($error, $ack->getError());
    }

    public function testTheRegistrationEventIdIsDerivedFromTheMessageKey(): void
    {
        $this->eventFactory->expects($this->once())
            ->method('create')
            ->with($this->user, self::EXPECTED_EVENT_ID)
            ->willReturn($this->createMock(UserRegisteredEvent::class));

        $this->invokeProcess([[$this->message, $this->acknowledger()]]);
    }

    public function testAFailedCompletionIsLoggedAndDoesNotNack(): void
    {
        $this->processedMessages->failOnComplete();
        $this->expectOneRegistration();
        $this->logger->expects($this->once())->method('warning');
        $ack = $this->acknowledger();

        $this->invokeProcess([[$this->message, $ack]]);

        self::assertSame($this->user, $ack->getResult());
        self::assertNull($ack->getError());
    }

    public function testInvoke(): void
    {
        $handlerMock = $this->getMockBuilder(UserRegisteredBatchMessageHandler::class)
            ->disableOriginalConstructor()
            ->onlyMethods(['handle'])
            ->getMock();
        $ack = $this->acknowledger();

        $result = $handlerMock->__invoke($this->message, $ack);

        self::assertSame(1, $result);
        $ack->ack();
    }

    private function holdByAnotherWorker(): void
    {
        $this->processedMessages->claim(
            UserRegisteredMessage::class,
            $this->message->idempotencyKey()
        );
    }

    private function captureRescheduled(): \ArrayObject
    {
        $dispatched = new \ArrayObject();
        $this->bus->method('dispatch')->willReturnCallback(
            static function (Envelope $envelope) use ($dispatched): Envelope {
                $dispatched->append($envelope);

                return $envelope;
            }
        );

        return $dispatched;
    }

    private function expectOneRegistration(): void
    {
        $event = $this->createMock(UserRegisteredEvent::class);

        $this->eventFactory->expects($this->once())->method('create')->willReturn($event);
        $this->userRepository->expects($this->once())->method('save')->with($this->user);
        $this->eventBus->expects($this->once())->method('publish')->with($event);
    }

    private function isDone(): bool
    {
        return $this->processedMessages->isDone(
            UserRegisteredMessage::class,
            $this->message->idempotencyKey()
        );
    }

    private function acknowledger(): Acknowledger
    {
        return new Acknowledger(
            UserRegisteredBatchMessageHandler::class,
            static function (): void {
            }
        );
    }

    /**
     * @param list<array{0: UserRegisteredMessage, 1: Acknowledger}> $jobs
     */
    private function invokeProcess(array $jobs): void
    {
        $method = (new \ReflectionClass($this->handler))->getMethod('process');
        $method->invokeArgs($this->handler, [$jobs]);
    }
}
