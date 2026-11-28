<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\AvatarKeyFactory;
use App\User\Domain\Contract\AvatarStorageInterface;

final class AvatarKeyFactoryTest extends UnitTestCase
{
    public function testKeysAreServerSideRandomWebpNames(): void
    {
        $key = (new AvatarKeyFactory())->create();

        $this->assertMatchesRegularExpression('/^' . AvatarStorageInterface::KEY_PATTERN . '$/D', $key);
    }

    public function testKeysAreUnique(): void
    {
        $factory = new AvatarKeyFactory();

        $this->assertNotSame($factory->create(), $factory->create());
    }
}
