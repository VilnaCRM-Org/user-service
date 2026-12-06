<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Service;

use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Service\PasswordResetConfirmationService;
use App\User\Application\Validator\PasswordResetTokenValidatorInterface;
use App\User\Domain\Contract\PasswordHasherInterface;
use App\User\Domain\Entity\PasswordResetTokenInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\PasswordResetTokenRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;

final class PasswordResetConfirmationServiceTest extends UnitTestCase
{
    public function testConfirmMakesTheResetPasswordAKnownPassword(): void
    {
        $user = $this->createUserWithUnknownPassword();
        $users = $this->createMock(UserRepositoryInterface::class);
        $users->method('findById')->willReturn($user);
        $users->expects($this->once())->method('save')->with($user);

        $this->createService($user, $users)->confirm(
            $this->faker->lexify('??????'),
            $this->faker->password()
        );

        $this->assertTrue($user->hasPassword());
        $this->assertSame('new-hash', $user->getPassword());
    }

    private function createUserWithUnknownPassword(): User
    {
        $user = new User(
            $this->faker->safeEmail(),
            $this->faker->lexify('??'),
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))
                ->transformFromString($this->faker->uuid()),
        );
        $user->markPasswordAsUnknown();
        $this->assertFalse($user->hasPassword());

        return $user;
    }

    private function createService(
        User $user,
        UserRepositoryInterface $users
    ): PasswordResetConfirmationService {
        $token = $this->createMock(PasswordResetTokenInterface::class);
        $token->method('getUserID')->willReturn($user->getId());
        $tokens = $this->createMock(PasswordResetTokenRepositoryInterface::class);
        $tokens->method('findByToken')->willReturn($token);
        $hasher = $this->createMock(PasswordHasherInterface::class);
        $hasher->method('hash')->willReturn('new-hash');

        return new PasswordResetConfirmationService(
            $tokens,
            $users,
            $hasher,
            $this->createMock(PasswordResetTokenValidatorInterface::class),
            $this->createMock(PasskeyCredentialRepositoryInterface::class),
        );
    }
}
