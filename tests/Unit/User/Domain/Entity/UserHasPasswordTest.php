<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Entity;

use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\User;

final class UserHasPasswordTest extends UnitTestCase
{
    public function testNewUserHasAKnownPasswordByDefault(): void
    {
        $this->assertTrue($this->createUser()->hasPassword());
    }

    public function testHasPasswordCanBeCleared(): void
    {
        $user = $this->createUser();

        $user->setHasPassword(false);

        $this->assertFalse($user->hasPassword());
    }

    public function testHasPasswordCanBeSetAgain(): void
    {
        $user = $this->createUser();
        $user->setHasPassword(false);

        $user->setHasPassword(true);

        $this->assertTrue($user->hasPassword());
    }

    private function createUser(): User
    {
        return new User(
            $this->faker->safeEmail(),
            $this->faker->lexify('??'),
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))
                ->transformFromString($this->faker->uuid()),
        );
    }
}
