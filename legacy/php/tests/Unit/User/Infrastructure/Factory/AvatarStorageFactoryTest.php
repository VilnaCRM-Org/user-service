<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Infrastructure\Factory\AvatarStorageFactory;
use Symfony\Component\DependencyInjection\ServiceLocator;

final class AvatarStorageFactoryTest extends UnitTestCase
{
    public function testS3DriverSelectsTheS3Adapter(): void
    {
        $s3 = $this->createMock(AvatarStorageInterface::class);
        $factory = new AvatarStorageFactory('s3', $this->locator($s3, null));

        $this->assertSame($s3, $factory->create());
    }

    public function testLocalDriverSelectsTheLocalAdapterAndNeverBuildsS3(): void
    {
        $local = $this->createMock(AvatarStorageInterface::class);
        $factory = new AvatarStorageFactory('local', $this->locator(null, $local));

        $this->assertSame($local, $factory->create());
    }

    public function testUnknownDriverIsRejected(): void
    {
        $factory = new AvatarStorageFactory(
            'gcs',
            $this->locator(
                $this->createMock(AvatarStorageInterface::class),
                $this->createMock(AvatarStorageInterface::class)
            )
        );

        $this->expectException(\InvalidArgumentException::class);
        $this->expectExceptionMessage('Unsupported AVATAR_STORAGE_DRIVER "gcs"');

        $factory->create();
    }

    private function locator(
        ?AvatarStorageInterface $s3,
        ?AvatarStorageInterface $local
    ): ServiceLocator {
        return new ServiceLocator([
            's3' => static fn (): AvatarStorageInterface => $s3
                ?? throw new \LogicException('The s3 adapter must not be built.'),
            'local' => static fn (): AvatarStorageInterface => $local
                ?? throw new \LogicException('The local adapter must not be built.'),
        ]);
    }
}
