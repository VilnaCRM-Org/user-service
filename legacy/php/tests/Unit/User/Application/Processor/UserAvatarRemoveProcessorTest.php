<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Processor;

use ApiPlatform\Metadata\Delete;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\RemoveUserAvatarCommand;
use App\User\Application\Factory\RemoveUserAvatarCommandFactoryInterface;
use App\User\Application\Processor\UserAvatarRemoveProcessor;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Validator\OwnershipValidatorInterface;
use App\User\Domain\Entity\User;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\Security\Core\Exception\AccessDeniedException;

final class UserAvatarRemoveProcessorTest extends UnitTestCase
{
    private GetUserQueryHandlerInterface&MockObject $getUser;
    private OwnershipValidatorInterface&MockObject $ownership;
    private RemoveUserAvatarCommandFactoryInterface&MockObject $commandFactory;
    private CommandBusInterface&MockObject $commandBus;
    private User&MockObject $user;
    private UserAvatarRemoveProcessor $processor;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->getUser = $this->createMock(GetUserQueryHandlerInterface::class);
        $this->ownership = $this->createMock(OwnershipValidatorInterface::class);
        $this->commandFactory = $this->createMock(RemoveUserAvatarCommandFactoryInterface::class);
        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->user = $this->createMock(User::class);
        $this->user->method('getId')->willReturn('user-id');
        $this->processor = new UserAvatarRemoveProcessor(
            $this->getUser,
            $this->ownership,
            $this->commandFactory,
            $this->commandBus
        );
    }

    public function testDispatchesTheRemovalForTheOwner(): void
    {
        $this->getUser->expects($this->once())->method('handle')->with('user-id')
            ->willReturn($this->user);
        $this->ownership->expects($this->once())->method('assertOwnership')->with('user-id');
        $command = new RemoveUserAvatarCommand($this->user);
        $this->commandFactory->expects($this->once())->method('create')
            ->with($this->user)->willReturn($command);
        $this->commandBus->expects($this->once())->method('dispatch')->with($command);

        $this->assertNull($this->processor->process(null, new Delete(), ['id' => 'user-id']));
    }

    public function testNothingIsDispatchedForANonOwner(): void
    {
        $this->getUser->method('handle')->willReturn($this->user);
        $this->ownership->method('assertOwnership')
            ->willThrowException(new AccessDeniedException());
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(AccessDeniedException::class);

        $this->processor->process(null, new Delete(), ['id' => 'user-id']);
    }
}
