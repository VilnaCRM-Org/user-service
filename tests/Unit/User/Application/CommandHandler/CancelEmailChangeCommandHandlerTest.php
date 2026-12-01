<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory as SharedUuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\CancelEmailChangeCommand;
use App\User\Application\CommandHandler\CancelEmailChangeCommandHandler;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Entity\User;
use App\User\Domain\Event\UserUpdatedEvent;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;

final class CancelEmailChangeCommandHandlerTest extends UnitTestCase
{
    public function testCancellingLeavesTheAccountUnchangedAndDropsTheRequest(): void
    {
        $user = $this->createUser();
        $user->setConfirmed(true);
        $user->setPendingEmail('new@example.com');
        $userRepository = $this->createMock(UserRepositoryInterface::class);
        $userRepository->expects($this->once())->method('save')->with($user);
        $requestRepository = $this->createMock(EmailChangeRequestRepositoryInterface::class);
        $requestRepository->expects($this->once())
            ->method('deleteByUserId')
            ->with($user->getId());
        $handler = new CancelEmailChangeCommandHandler(
            $this->createEventBus(),
            $this->createEventIdFactory(),
            $userRepository,
            $requestRepository,
            $this->createEventFactory($user),
        );

        $handler->__invoke(new CancelEmailChangeCommand($user, $this->createRequest($user)));

        $this->assertNull($user->getPendingEmail());
        $this->assertSame('old@example.com', $user->getEmail());
        $this->assertTrue($user->isConfirmed());
    }

    private function createEventBus(): EventBusInterface
    {
        $eventBus = $this->createMock(EventBusInterface::class);
        $eventBus->expects($this->once())
            ->method('publish')
            ->with($this->isInstanceOf(UserUpdatedEvent::class));

        return $eventBus;
    }

    private function createUser(): User
    {
        return (new UserFactory())->create(
            'old@example.com',
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new SharedUuidFactory()))
                ->transformFromString($this->faker->uuid())
        );
    }

    private function createEventIdFactory(): EventIdFactoryInterface
    {
        $eventIdFactory = $this->createMock(EventIdFactoryInterface::class);
        $eventIdFactory->method('generate')->willReturn('event-id');

        return $eventIdFactory;
    }

    private function createEventFactory(User $user): UserUpdateEventFactoryInterface
    {
        $eventFactory = $this->createMock(UserUpdateEventFactoryInterface::class);
        $eventFactory->expects($this->once())
            ->method('createUserUpdated')
            ->with($user, null, false, 'event-id')
            ->willReturn(
                new UserUpdatedEvent($user->getId(), 'old@example.com', null, false, 'event-id')
            );

        return $eventFactory;
    }

    private function createRequest(User $user): EmailChangeRequest
    {
        return new EmailChangeRequest(
            'c',
            'x',
            $user->getId(),
            'old@example.com',
            'new@example.com',
            new DateTimeImmutable('+1 hour'),
            new DateTimeImmutable()
        );
    }
}
