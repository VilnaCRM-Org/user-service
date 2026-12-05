<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\MessageHandler;

use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Message\UserRegisteredMessage;
use App\User\Application\MessageHandler\UserRegisteredBatchMessageHandler;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Event\UserRegisteredEvent;
use App\User\Domain\Factory\Event\UserRegisteredEventFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use Symfony\Component\Messenger\Handler\Acknowledger;
use Symfony\Component\Uid\Factory\UuidFactory;

final class UserRegisteredBatchMessageHandlerTest extends UnitTestCase
{
    private UserRepositoryInterface $userRepository;
    private EventBusInterface $eventBus;
    private UserRegisteredEventFactoryInterface $registeredEventFactory;
    private ProcessedMessageRepositoryInterface $processedMessages;
    private UuidFactory $mockUuidFactory;
    private UuidFactory $uuidFactory;
    private UserRegisteredBatchMessageHandler $handler;
    private Acknowledger $ack;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->userRepository =
            $this->createMock(UserRepositoryInterface::class);
        $this->eventBus = $this->createMock(EventBusInterface::class);
        $this->registeredEventFactory =
            $this->createMock(UserRegisteredEventFactoryInterface::class);
        $this->processedMessages =
            $this->createMock(ProcessedMessageRepositoryInterface::class);
        $this->mockUuidFactory = $this->createMock(UuidFactory::class);
        $this->uuidFactory = new UuidFactory();
        $this->ack = new Acknowledger(
            UserRegisteredBatchMessageHandler::class,
            static function (): void {
            }
        );

        $this->handler = new UserRegisteredBatchMessageHandler(
            $this->userRepository,
            $this->eventBus,
            $this->registeredEventFactory,
            $this->mockUuidFactory,
            $this->processedMessages
        );
    }

    #[\Override]
    protected function tearDown(): void
    {
        if (isset($this->ack) && !$this->ack->isAcknowledged()) {
            $this->ack->ack();
        }

        parent::tearDown();
    }

    public function testProcess(): void
    {
        $user = $this->createMock(UserInterface::class);
        $message = new UserRegisteredMessage($user);

        $this->testProcessSetExpectations($user);
        $this->processedMessages->expects($this->once())
            ->method('markProcessed')
            ->with(UserRegisteredMessage::class, $user->getId());

        $this->invokeProcess([[$message, $this->ack]]);

        self::assertTrue($this->ack->isAcknowledged());
        self::assertSame($user, $this->ack->getResult());
    }

    public function testRedeliveredMessageHasOneSideEffect(): void
    {
        $user = $this->createMock(UserInterface::class);
        $user->method('getId')->willReturn($this->faker->uuid());
        $message = new UserRegisteredMessage($user);
        $secondAck = new Acknowledger(
            UserRegisteredBatchMessageHandler::class,
            static function (): void {
            }
        );

        $this->expectOneRegistration($user);

        $this->invokeProcess([[$message, $this->ack], [$message, $secondAck]]);

        self::assertTrue($this->ack->isAcknowledged());
        self::assertTrue($secondAck->isAcknowledged());
        self::assertSame($user, $secondAck->getResult());
        self::assertNull($secondAck->getError());
    }

    public function testProcessFailure(): void
    {
        $user = $this->createMock(UserInterface::class);
        $message = new UserRegisteredMessage($user);

        $this->userRepository
            ->expects($this->once())
            ->method('save')
            ->with($user)
            ->will($this->throwException(new \Exception()));

        $jobs = [[$message, $this->ack]];

        $reflection = new \ReflectionClass($this->handler);
        $method = $reflection->getMethod('process');
        $method->invokeArgs($this->handler, [$jobs]);

        self::assertTrue($this->ack->isAcknowledged());
        self::assertInstanceOf(\Exception::class, $this->ack->getError());
    }

    public function testInvoke(): void
    {
        $user = $this->createMock(UserInterface::class);
        $message = new UserRegisteredMessage($user);

        $handlerMock = $this->getMockBuilder(
            UserRegisteredBatchMessageHandler::class
        )
            ->disableOriginalConstructor()
            ->onlyMethods(['handle'])
            ->getMock();

        $result = $handlerMock->__invoke($message, $this->ack);

        $this->assertSame(1, $result);
        $this->ack->ack();
    }

    private function testProcessSetExpectations(
        UserInterface $user
    ): void {
        $uuid = $this->uuidFactory->create();
        $event = $this->createMock(UserRegisteredEvent::class);

        $this->mockUuidFactory->expects($this->once())
            ->method('create')
            ->willReturn($uuid);

        $this->registeredEventFactory->expects($this->once())
            ->method('create')
            ->with($user, $uuid)
            ->willReturn($event);

        $this->userRepository
            ->expects($this->once())
            ->method('save')
            ->with($user);

        $this->eventBus
            ->expects($this->once())
            ->method('publish')
            ->with($event);
    }

    private function expectOneRegistration(UserInterface $user): void
    {
        $processed = [];

        $this->processedMessages->method('hasProcessed')->willReturnCallback(
            static function (string $type, string $id) use (&$processed): bool {
                return isset($processed[$type . $id]);
            }
        );
        $this->processedMessages->expects($this->once())
            ->method('markProcessed')
            ->with(UserRegisteredMessage::class, $user->getId())
            ->willReturnCallback(
                static function (string $type, string $id) use (&$processed): void {
                    $processed[$type . $id] = true;
                }
            );
        $this->registeredEventFactory->method('create')
            ->willReturn($this->createMock(UserRegisteredEvent::class));
        $this->mockUuidFactory->method('create')->willReturn($this->uuidFactory->create());
        $this->userRepository->expects($this->once())->method('save')->with($user);
        $this->eventBus->expects($this->once())->method('publish');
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
