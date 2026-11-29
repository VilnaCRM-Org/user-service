<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Factory;

use App\OAuth\Application\Factory\OAuthUserFactory;
use App\OAuth\Domain\ValueObject\OAuthUserProfile;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Domain\Contract\PasswordHasherInterface;

final class OAuthUserFactoryTest extends UnitTestCase
{
    public function testCreatedAccountHasNoKnownPassword(): void
    {
        $hasher = $this->createMock(PasswordHasherInterface::class);
        $hasher->method('hash')->willReturn('random-hash');
        $eventIdFactory = $this->createMock(EventIdFactoryInterface::class);
        $eventIdFactory->method('generate')->willReturn($this->faker->uuid());
        $uuidTransformer = new UuidTransformer(new UuidFactory());
        $factory = new OAuthUserFactory($hasher, $eventIdFactory, $uuidTransformer);

        $user = $factory->create(new OAuthUserProfile(
            $this->faker->safeEmail(),
            'Jo',
            $this->faker->uuid(),
            true
        ));

        $this->assertFalse($user->hasPassword());
        $this->assertSame('random-hash', $user->getPassword());
        $this->assertTrue($user->isConfirmed());
    }
}
