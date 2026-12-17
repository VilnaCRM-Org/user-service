<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Factory;

use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\ConfirmEmailChangeCommandFactory;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Factory\UserFactory;
use DateTimeImmutable;

final class ConfirmEmailChangeCommandFactoryTest extends UnitTestCase
{
    public function testCreateCarriesTheUserAndTheRequest(): void
    {
        $user = (new UserFactory())->create(
            $this->faker->email(),
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->faker->uuid())
        );
        $request = new EmailChangeRequest(
            'c',
            'x',
            $user->getId(),
            'o@example.com',
            'n@example.com',
            new DateTimeImmutable('+1 hour'),
            new DateTimeImmutable()
        );

        $command = (new ConfirmEmailChangeCommandFactory())->create($user, $request);

        $this->assertSame($user, $command->user);
        $this->assertSame($request, $command->request);
    }
}
