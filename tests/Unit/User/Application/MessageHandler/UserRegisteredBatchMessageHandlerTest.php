<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\MessageHandler;

use App\Shared\Application\Bus\Guard\IdempotentMessageGuard;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Domain\ValueObject\ClaimResult;
use App\Tests\Unit\Shared\Infrastructure\Bus\Stub\InMemoryProcessedMessageRepository;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Message\UserRegisteredMessage;
use App\User\Application\MessageHandler\UserRegisteredBatchMessageHandler;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Event\UserRegisteredEvent;
use App\User\Domain\Factory\Event\UserRegisteredEventFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use PHPUnit\Framework\MockObject\MockObject;
use Psr\Log\LoggerInterface;
use RuntimeException;
use Symfony\Component\Messenger\Exception\RecoverableMessageHandlingException;
use Symfony\Component\Messenger\Handler\Acknowledger;
use Symfony\Component\Uid\Factory\UuidFactory;

final class UserRegisteredBatchMessageHandlerTest extends UnitTestCase
{
    private UserRepositoryInterface&MockObject $userRepository;
    private EventBusInterface&MockObject $eventBus;
    private UserRegisteredEventFactoryInterface&MockObject $eventFactory;
    private InMemoryProcessedMessageRepository $processedMessages;
    private LoggerInterface&MockObject $logger;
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
        $this->handler = new UserRegisteredBatchMessageHandler(
            $this->userRepository,
            $this->eventBus,
            $this->eventFactory,
            new UuidFactory(),
            new IdempotentMessageGuard($this->processedMessages, $this->logger)
        );
        $this->user = $this->createMock(UserInterface::class);
        $this->user->method('getId')->willReturn($this->faker->uuid());
        $this->message = new UserRegisteredMessage($this->user);
    }

    public function testProcessRegistersTheUserAndAcknowledges(): void
    {
        $this->expectOneRegistration();
        $ack = $this->acknowledger();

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

    public function testAMessageHeldByAnotherWorkerIsNackedForALaterRetry(): void
    {
        self::assertSame(ClaimResult::Claimed, $this->processedMessages->claim(
            UserRegisteredMessage::class,
            $this->message->idempotencyKey()
        )->result);
        $this->userRepository->expects($this->never())->method('save');
        $ack = $this->acknowledger();

        $this->invokeProcess([[$this->message, $ack]]);

        self::assertInstanceOf(RecoverableMessageHandlingException::class, $ack->getError());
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
