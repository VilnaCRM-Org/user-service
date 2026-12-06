<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\RemoveUserAvatarCommand;
use App\User\Application\CommandHandler\RemoveUserAvatarCommandHandler;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use PHPUnit\Framework\MockObject\MockObject;

final class RemoveUserAvatarCommandHandlerTest extends UnitTestCase
{
    private AvatarStorageInterface&MockObject $storage;
    private UserRepositoryInterface&MockObject $repository;
    private UserInterface&MockObject $user;
    private RemoveUserAvatarCommandHandler $handler;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->storage = $this->createMock(AvatarStorageInterface::class);
        $this->repository = $this->createMock(UserRepositoryInterface::class);
        $this->user = $this->createMock(UserInterface::class);
        $this->handler = new RemoveUserAvatarCommandHandler($this->storage, $this->repository);
    }

    public function testSavesTheUserThenDeletesTheStoredObject(): void
    {
        $this->user->expects($this->once())->method('setAvatar')
            ->with(null, null)->willReturn('old.webp');
        $calls = [];
        $this->repository->method('save')->willReturnCallback(
            static function () use (&$calls): void {
                $calls[] = 'save';
            }
        );
        $this->storage->method('delete')->willReturnCallback(
            static function (string $key) use (&$calls): void {
                $calls[] = 'delete:' . $key;
            }
        );

        ($this->handler)(new RemoveUserAvatarCommand($this->user));

        $this->assertSame(['save', 'delete:old.webp'], $calls);
    }

    public function testIsANoOpWhenTheUserHasNoAvatar(): void
    {
        $this->user->method('setAvatar')->willReturn(null);
        $this->repository->expects($this->never())->method('save');
        $this->storage->expects($this->never())->method('delete');

        ($this->handler)(new RemoveUserAvatarCommand($this->user));
    }
}
