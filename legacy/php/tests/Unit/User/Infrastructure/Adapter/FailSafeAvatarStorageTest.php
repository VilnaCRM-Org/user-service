<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Adapter;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Exception\AvatarStorageException;
use App\User\Infrastructure\Adapter\FailSafeAvatarStorage;
use PHPUnit\Framework\MockObject\MockObject;
use Psr\Log\LoggerInterface;

final class FailSafeAvatarStorageTest extends UnitTestCase
{
    private AvatarStorageInterface&MockObject $inner;
    private LoggerInterface&MockObject $logger;
    private FailSafeAvatarStorage $storage;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->inner = $this->createMock(AvatarStorageInterface::class);
        $this->logger = $this->createMock(LoggerInterface::class);
        $this->storage = new FailSafeAvatarStorage($this->inner, $this->logger);
    }

    public function testPutDelegatesAndPropagatesFailures(): void
    {
        $this->inner->expects($this->once())->method('put')
            ->with('k.webp', 'bytes', 'image/webp')
            ->willThrowException(new AvatarStorageException('boom'));

        $this->expectException(AvatarStorageException::class);

        $this->storage->put('k.webp', 'bytes', 'image/webp');
    }

    public function testGetDelegates(): void
    {
        $this->inner->expects($this->once())->method('get')->with('k.webp')->willReturn('bytes');

        $this->assertSame('bytes', $this->storage->get('k.webp'));
    }

    public function testDeleteDelegates(): void
    {
        $this->inner->expects($this->once())->method('delete')->with('k.webp');
        $this->logger->expects($this->never())->method('warning');

        $this->storage->delete('k.webp');
    }

    public function testDeleteSwallowsAndLogsStorageFailures(): void
    {
        $this->inner->method('delete')->willThrowException(new AvatarStorageException('read only'));
        $this->logger->expects($this->once())->method('warning')->with(
            'Orphaned avatar object could not be deleted',
            [
                'operation' => 'avatar.cleanup',
                'avatar_key' => 'k.webp',
                'error' => 'read only',
            ]
        );

        $this->storage->delete('k.webp');
    }
}
