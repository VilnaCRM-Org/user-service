<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\RemoveUserAvatarCommandFactory;
use App\User\Application\Factory\UploadUserAvatarCommandFactory;
use App\User\Domain\Entity\UserInterface;

final class AvatarCommandFactoriesTest extends UnitTestCase
{
    public function testUploadFactoryCarriesUserAndBytes(): void
    {
        $user = $this->createMock(UserInterface::class);

        $command = (new UploadUserAvatarCommandFactory())->create($user, 'bytes');

        $this->assertSame($user, $command->user);
        $this->assertSame('bytes', $command->contents);
    }

    public function testRemoveFactoryCarriesUser(): void
    {
        $user = $this->createMock(UserInterface::class);

        $command = (new RemoveUserAvatarCommandFactory())->create($user);

        $this->assertSame($user, $command->user);
    }
}
