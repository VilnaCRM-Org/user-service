<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Processor;

use ApiPlatform\Metadata\Post;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\UploadUserAvatarCommand;
use App\User\Application\Factory\UploadUserAvatarCommandFactoryInterface;
use App\User\Application\Processor\UserAvatarUploadProcessor;
use App\User\Application\Provider\AvatarUploadContentProvider;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Validator\OwnershipValidatorInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\InvalidAvatarException;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpFoundation\File\UploadedFile;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\RequestStack;
use Symfony\Component\Security\Core\Exception\AccessDeniedException;

final class UserAvatarUploadProcessorTest extends UnitTestCase
{
    private GetUserQueryHandlerInterface&MockObject $getUser;
    private OwnershipValidatorInterface&MockObject $ownership;
    private UploadUserAvatarCommandFactoryInterface&MockObject $commandFactory;
    private CommandBusInterface&MockObject $commandBus;
    private User&MockObject $user;
    private string $tempFile;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->getUser = $this->createMock(GetUserQueryHandlerInterface::class);
        $this->ownership = $this->createMock(OwnershipValidatorInterface::class);
        $this->commandFactory = $this->createMock(UploadUserAvatarCommandFactoryInterface::class);
        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->user = $this->createMock(User::class);
        $this->user->method('getId')->willReturn('user-id');
        $this->tempFile = (string) tempnam(sys_get_temp_dir(), 'avatar-proc-');
        file_put_contents($this->tempFile, 'raw-bytes');
    }

    #[\Override]
    protected function tearDown(): void
    {
        if (is_file($this->tempFile)) {
            unlink($this->tempFile);
        }
        parent::tearDown();
    }

    public function testDispatchesTheUploadForTheOwnerAndReturnsTheUser(): void
    {
        $this->getUser->expects($this->once())->method('handle')->with('user-id')
            ->willReturn($this->user);
        $this->ownership->expects($this->once())->method('assertOwnership')->with('user-id');
        $command = new UploadUserAvatarCommand($this->user, 'raw-bytes');
        $this->commandFactory->expects($this->once())->method('create')
            ->with($this->user, 'raw-bytes')->willReturn($command);
        $this->commandBus->expects($this->once())->method('dispatch')->with($command);

        $result = $this->processor($this->requestWithFile())->process(
            null,
            new Post(),
            ['id' => 'user-id']
        );

        $this->assertSame($this->user, $result);
    }

    public function testNothingIsDispatchedForANonOwner(): void
    {
        $this->getUser->method('handle')->willReturn($this->user);
        $this->ownership->method('assertOwnership')
            ->willThrowException(new AccessDeniedException());
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(AccessDeniedException::class);

        $this->processor($this->requestWithFile())->process(null, new Post(), ['id' => 'user-id']);
    }

    public function testAMissingFilePartIsAValidationError(): void
    {
        $this->getUser->method('handle')->willReturn($this->user);
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(InvalidAvatarException::class);

        $this->processor(new Request())->process(null, new Post(), ['id' => 'user-id']);
    }

    private function requestWithFile(): Request
    {
        return new Request([], [], [], [], [
            AvatarUploadContentProvider::FIELD_NAME => new UploadedFile(
                $this->tempFile,
                'a.png',
                'image/png',
                UPLOAD_ERR_OK,
                true
            ),
        ]);
    }

    private function processor(Request $request): UserAvatarUploadProcessor
    {
        $stack = new RequestStack();
        $stack->push($request);

        return new UserAvatarUploadProcessor(
            $this->getUser,
            $this->ownership,
            new AvatarUploadContentProvider($stack, 1024),
            $this->commandFactory,
            $this->commandBus
        );
    }
}
