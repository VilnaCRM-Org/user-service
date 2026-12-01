<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\RemoveUserAvatarCommand;
use App\User\Application\Factory\RemoveUserAvatarCommandFactoryInterface;
use App\User\Application\Resolver\RemoveAvatarMutationResolver;
use App\User\Domain\Entity\User;

final class RemoveAvatarMutationResolverTest extends UnitTestCase
{
    public function testDispatchesTheRemovalAndReturnsTheUser(): void
    {
        $user = $this->createMock(User::class);
        $command = new RemoveUserAvatarCommand($user);
        $factory = $this->createMock(RemoveUserAvatarCommandFactoryInterface::class);
        $factory->expects($this->once())->method('create')->with($user)->willReturn($command);
        $bus = $this->createMock(CommandBusInterface::class);
        $bus->expects($this->once())->method('dispatch')->with($command);

        $result = (new RemoveAvatarMutationResolver($bus, $factory))($user, []);

        $this->assertSame($user, $result);
    }
}
