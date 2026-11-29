<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Infrastructure\Factory\AvatarStorageFactory;

final class AvatarStorageFactoryTest extends UnitTestCase
{
    public function testS3DriverSelectsTheS3Adapter(): void
    {
        [$s3, $local] = $this->adapters();

        $this->assertSame($s3, (new AvatarStorageFactory('s3', $s3, $local))->create());
    }

    public function testLocalDriverSelectsTheLocalAdapter(): void
    {
        [$s3, $local] = $this->adapters();

        $this->assertSame($local, (new AvatarStorageFactory('local', $s3, $local))->create());
    }

    public function testUnknownDriverIsRejected(): void
    {
        [$s3, $local] = $this->adapters();

        $this->expectException(\InvalidArgumentException::class);
        $this->expectExceptionMessage('Unsupported AVATAR_STORAGE_DRIVER "gcs"');

        (new AvatarStorageFactory('gcs', $s3, $local))->create();
    }

    /**
     * @return array{AvatarStorageInterface, AvatarStorageInterface}
     */
    private function adapters(): array
    {
        return [
            $this->createMock(AvatarStorageInterface::class),
            $this->createMock(AvatarStorageInterface::class),
        ];
    }
}
