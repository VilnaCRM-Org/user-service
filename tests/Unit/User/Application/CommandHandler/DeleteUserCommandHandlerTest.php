<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\DeleteUserCommand;
use App\User\Application\CommandHandler\DeleteUserCommandHandler;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Event\UserDeletedEvent;
use App\User\Domain\Factory\Event\UserDeletedEventFactoryInterface;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\Uid\Factory\UuidFactory;
use Symfony\Component\Uid\Uuid;

final class DeleteUserCommandHandlerTest extends UnitTestCase
{
    private UserRepositoryInterface&MockObject $userRepository;
    private EventBusInterface&MockObject $eventBus;
    private UuidFactory&MockObject $uuidFactory;
    private UserDeletedEventFactoryInterface&MockObject $eventFactory;
    private PasskeyCredentialRepositoryInterface&MockObject $passkeyCredentialRepository;
    private AvatarStorageInterface&MockObject $avatarStorage;
    private DeleteUserCommandHandler $handler;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->eventBus = $this->createMock(EventBusInterface::class);
        $this->uuidFactory = $this->createMock(UuidFactory::class);
        $this->eventFactory = $this->createMock(UserDeletedEventFactoryInterface::class);
        $this->passkeyCredentialRepository = $this->createMock(
            PasskeyCredentialRepositoryInterface::class
        );
        $this->avatarStorage = $this->createMock(AvatarStorageInterface::class);
        $this->handler = new DeleteUserCommandHandler(
            $this->userRepository,
            $this->eventBus,
            $this->uuidFactory,
            $this->eventFactory,
            $this->passkeyCredentialRepository,
            $this->avatarStorage
        );
    }

    public function testInvokeDeletesUserAndPublishesEvent(): void
    {
        $userId = $this->faker->uuid();
        $user = $this->createMock(UserInterface::class);
        $user->method('getId')->willReturn($userId);
        $command = new DeleteUserCommand($user);

        $eventId = Uuid::v4();
        $event = $this->createMock(UserDeletedEvent::class);

        $this->expectDeletionAndPublication($user, $userId, $eventId, $event);

        $this->handler->__invoke($command);
    }

    public function testInvokeDeletesTheStoredAvatarOfTheUser(): void
    {
        $user = $this->createMock(UserInterface::class);
        $user->method('getAvatarKey')->willReturn('0123456789abcdef0123456789abcdef.webp');
        $this->uuidFactory->method('create')->willReturn(Uuid::v4());
        $this->eventFactory->method('create')
            ->willReturn($this->createMock(UserDeletedEvent::class));

        $this->avatarStorage->expects($this->once())
            ->method('delete')
            ->with('0123456789abcdef0123456789abcdef.webp');

        $this->handler->__invoke(new DeleteUserCommand($user));
    }

    public function testInvokeDoesNotTouchStorageWhenUserHasNoAvatar(): void
    {
        $user = $this->createMock(UserInterface::class);
        $user->method('getAvatarKey')->willReturn(null);
        $this->uuidFactory->method('create')->willReturn(Uuid::v4());
        $this->eventFactory->method('create')
            ->willReturn($this->createMock(UserDeletedEvent::class));

        $this->avatarStorage->expects($this->never())->method('delete');

        $this->handler->__invoke(new DeleteUserCommand($user));
    }

    private function expectDeletionAndPublication(
        UserInterface $user,
        string $userId,
        Uuid $eventId,
        UserDeletedEvent $event
    ): void {
        $this->userRepository->expects($this->once())
            ->method('delete')
            ->with($user);

        $this->passkeyCredentialRepository->expects($this->once())
            ->method('deleteByUserId')
            ->with($userId);

        $this->uuidFactory->expects($this->once())
            ->method('create')
            ->willReturn($eventId);

        $this->eventFactory->expects($this->once())
            ->method('create')
            ->with($user, (string) $eventId)
            ->willReturn($event);

        $this->eventBus->expects($this->once())
            ->method('publish')
            ->with($event);
    }
}
