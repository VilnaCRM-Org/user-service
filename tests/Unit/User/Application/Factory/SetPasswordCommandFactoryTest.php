<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Factory;

use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\SetPasswordCommandFactory;
use App\User\Domain\Factory\UserFactory;

final class SetPasswordCommandFactoryTest extends UnitTestCase
{
    public function testCreateCarriesEveryArgument(): void
    {
        $user = (new UserFactory())->create(
            $this->faker->email(),
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->faker->uuid())
        );

        $factory = new SetPasswordCommandFactory();
        $command = $factory->create($user, 'New1password', 'sid', '123456');

        $this->assertSame($user, $command->user);
        $this->assertSame('New1password', $command->newPassword);
        $this->assertSame('sid', $command->currentSessionId);
        $this->assertSame('123456', $command->twoFactorCode);
    }
}
