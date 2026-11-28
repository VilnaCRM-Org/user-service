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
    public function testCreateMarksTheRandomPasswordAsUnknownToTheOwner(): void
    {
        $user = $this->createFactory()->create($this->createProfile(true));

        $this->assertFalse($user->hasPassword());
    }

    public function testCreateConfirmsUserWithVerifiedEmail(): void
    {
        $user = $this->createFactory()->create($this->createProfile(true));

        $this->assertTrue($user->isConfirmed());
    }

    public function testCreateKeepsUserWithUnverifiedEmailUnconfirmed(): void
    {
        $user = $this->createFactory()->create($this->createProfile(false));

        $this->assertFalse($user->isConfirmed());
        $this->assertFalse($user->hasPassword());
    }

    private function createFactory(): OAuthUserFactory
    {
        $hasher = $this->createMock(PasswordHasherInterface::class);
        $hasher->method('hash')->willReturn($this->faker->sha256());
        $eventIds = $this->createMock(EventIdFactoryInterface::class);
        $eventIds->method('generate')->willReturn($this->faker->uuid());

        return new OAuthUserFactory(
            $hasher,
            $eventIds,
            new UuidTransformer(new UuidFactory()),
        );
    }

    private function createProfile(bool $emailVerified): OAuthUserProfile
    {
        return new OAuthUserProfile(
            $this->faker->safeEmail(),
            $this->faker->name(),
            $this->faker->uuid(),
            $emailVerified,
        );
    }
}
