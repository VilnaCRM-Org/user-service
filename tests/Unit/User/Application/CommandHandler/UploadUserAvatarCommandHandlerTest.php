<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\UploadUserAvatarCommand;
use App\User\Application\CommandHandler\UploadUserAvatarCommandHandler;
use App\User\Application\Factory\AvatarKeyFactoryInterface;
use App\User\Domain\Contract\AvatarImageNormalizerInterface;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Contract\AvatarUrlResolverInterface;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Exception\InvalidAvatarException;
use App\User\Domain\Repository\UserRepositoryInterface;
use PHPUnit\Framework\MockObject\MockObject;

final class UploadUserAvatarCommandHandlerTest extends UnitTestCase
{
    private AvatarImageNormalizerInterface&MockObject $normalizer;
    private AvatarKeyFactoryInterface&MockObject $keyFactory;
    private AvatarStorageInterface&MockObject $storage;
    private AvatarUrlResolverInterface&MockObject $urlResolver;
    private UserRepositoryInterface&MockObject $repository;
    private UserInterface&MockObject $user;
    private UploadUserAvatarCommandHandler $handler;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->normalizer = $this->createMock(AvatarImageNormalizerInterface::class);
        $this->keyFactory = $this->createMock(AvatarKeyFactoryInterface::class);
        $this->storage = $this->createMock(AvatarStorageInterface::class);
        $this->urlResolver = $this->createMock(AvatarUrlResolverInterface::class);
        $this->repository = $this->createMock(UserRepositoryInterface::class);
        $this->user = $this->createMock(UserInterface::class);
        $this->handler = new UploadUserAvatarCommandHandler(
            $this->normalizer,
            $this->keyFactory,
            $this->storage,
            $this->urlResolver,
            $this->repository
        );
    }

    public function testStoresTheReencodedImageAssignsItAndSavesTheUser(): void
    {
        $this->normalizer->expects($this->once())->method('normalize')
            ->with('raw')->willReturn('webp');
        $this->keyFactory->method('create')->willReturn('new.webp');
        $this->urlResolver->method('resolve')->with('new.webp')->willReturn('https://cdn/new.webp');
        $this->storage->expects($this->once())->method('put')
            ->with('new.webp', 'webp', 'image/webp');
        $this->storage->expects($this->never())->method('delete');
        $this->user->expects($this->once())->method('changeAvatar')
            ->with('new.webp', 'https://cdn/new.webp')->willReturn(null);
        $this->repository->expects($this->once())->method('save')->with($this->user);

        ($this->handler)(new UploadUserAvatarCommand($this->user, 'raw'));
    }

    public function testDeletesThePreviousObjectAfterTheUserWasSaved(): void
    {
        $this->normalizer->method('normalize')->willReturn('webp');
        $this->keyFactory->method('create')->willReturn('new.webp');
        $this->urlResolver->method('resolve')->willReturn('https://cdn/new.webp');
        $this->user->method('changeAvatar')->willReturn('old.webp');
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

        ($this->handler)(new UploadUserAvatarCommand($this->user, 'raw'));

        $this->assertSame(['save', 'delete:old.webp'], $calls);
    }

    public function testNothingIsStoredWhenTheImageIsRejected(): void
    {
        $this->normalizer->method('normalize')
            ->willThrowException(new InvalidAvatarException('bad'));
        $this->storage->expects($this->never())->method('put');
        $this->repository->expects($this->never())->method('save');

        $this->expectException(InvalidAvatarException::class);

        ($this->handler)(new UploadUserAvatarCommand($this->user, 'raw'));
    }

    public function testTheNewObjectIsRemovedAgainWhenSavingTheUserFails(): void
    {
        $this->normalizer->method('normalize')->willReturn('webp');
        $this->keyFactory->method('create')->willReturn('new.webp');
        $this->urlResolver->method('resolve')->willReturn('https://cdn/new.webp');
        $this->user->method('changeAvatar')->willReturn('old.webp');
        $this->repository->method('save')->willThrowException(new \RuntimeException('db down'));
        $this->storage->expects($this->once())->method('delete')->with('new.webp');

        $this->expectException(\RuntimeException::class);
        $this->expectExceptionMessage('db down');

        ($this->handler)(new UploadUserAvatarCommand($this->user, 'raw'));
    }
}
