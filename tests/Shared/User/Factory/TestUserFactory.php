<?php

declare(strict_types=1);

namespace App\Tests\Shared\User\Factory;

use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\User\Domain\Collection\UserCollection;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\UserFactory;
use Faker\Generator;

final readonly class TestUserFactory
{
    public function __construct(private Generator $faker)
    {
    }

    public function user(string $email): User
    {
        $user = (new UserFactory())->create(
            $email,
            $this->faker->name(),
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->faker->uuid())
        );
        assert($user instanceof User);

        return $user;
    }

    public function users(int $count): UserCollection
    {
        $users = [];

        for ($index = 0; $index < $count; ++$index) {
            $users[] = $this->user($this->faker->unique()->email());
        }

        return new UserCollection($users);
    }
}
