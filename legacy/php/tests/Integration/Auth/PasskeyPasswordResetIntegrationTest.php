<?php

declare(strict_types=1);

namespace App\Tests\Integration\Auth;

use App\User\Application\Service\PasswordResetConfirmationService;
use App\User\Domain\Factory\PasswordResetTokenFactoryInterface;
use App\User\Domain\Repository\PasswordResetTokenRepositoryInterface;

final class PasskeyPasswordResetIntegrationTest extends PasskeyWebauthnRestTestCase
{
    public function testPasswordResetRemovesPasskeysEnrolledDuringSignUp(): void
    {
        $email = strtolower($this->faker->unique()->safeEmail());
        $authenticator = $this->createAuthenticator();
        $this->completeSignUp($email, $authenticator);
        $user = $this->userRepository->findByEmail($email);
        $this->assertNotNull($user);
        $this->requireStoredCredential($authenticator->credentialId());

        $this->confirmPasswordReset($user->getId());

        $this->assertNull($this->findStoredCredential($authenticator->credentialId()));
        $this->assertInvalidCredentialResponse($this->completeSignIn($user, $authenticator, 1));
    }

    public function testPasswordResetKeepsPasskeysOfOtherUsers(): void
    {
        $owner = $this->createUser();
        $other = $this->createUser();
        $ownerAuthenticator = $this->createAuthenticator();
        $otherAuthenticator = $this->createAuthenticator();
        $this->registerPasskey($owner, $ownerAuthenticator, 1);
        $this->registerPasskey($other, $otherAuthenticator, 1);

        $this->confirmPasswordReset($owner->getId());

        $this->assertNull($this->findStoredCredential($ownerAuthenticator->credentialId()));
        $this->requireStoredCredential($otherAuthenticator->credentialId());
    }

    private function confirmPasswordReset(string $userId): void
    {
        $tokenFactory = $this->container->get(PasswordResetTokenFactoryInterface::class);
        $token = $tokenFactory->create($userId);
        $this->container->get(PasswordResetTokenRepositoryInterface::class)->save($token);
        $plainToken = $token->getPlainToken() ?? $token->getTokenValue();

        $this->container->get(PasswordResetConfirmationService::class)->confirm(
            $plainToken,
            $this->faker->password(12, 20)
        );
    }
}
