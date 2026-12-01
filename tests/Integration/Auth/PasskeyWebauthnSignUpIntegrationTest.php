<?php

declare(strict_types=1);

namespace App\Tests\Integration\Auth;

use PHPUnit\Framework\Attributes\DataProvider;
use Symfony\Component\HttpFoundation\Response;

final class PasskeyWebauthnSignUpIntegrationTest extends PasskeyWebauthnRestTestCase
{
    public function testSignUpCompleteVerifiesRealAttestationAndIssuesTokens(): void
    {
        $email = strtolower($this->faker->unique()->safeEmail());
        $authenticator = $this->createAuthenticator();

        $response = $this->completeSignUp($email, $authenticator);

        $this->assertSame(
            Response::HTTP_OK,
            $response['response']->getStatusCode(),
            (string) $response['response']->getContent()
        );
        $this->assertFalse($response['body']['2fa_enabled'] ?? true);
        $this->assertNotSame('', $this->requireStringKey($response['body'], 'access_token'));
        $this->assertNotSame('', $this->requireStringKey($response['body'], 'refresh_token'));

        $user = $this->userRepository->findByEmail($email);
        $this->assertNotNull($user);
        $stored = $this->requireStoredCredential($authenticator->credentialId());
        $this->assertSame($user->getId(), $stored->getUserId());
    }

    #[DataProvider('invalidAuthenticatorProvider')]
    public function testSignUpCompleteRejectsInvalidAuthenticatorResponse(string $case): void
    {
        $email = strtolower($this->faker->unique()->safeEmail());
        $authenticator = $this->tamper($this->createAuthenticator(), $case);

        $response = $this->completeSignUp($email, $authenticator);

        $this->assertInvalidCredentialResponse($response);
        $this->assertArrayNotHasKey('access_token', $response['body']);
        $this->assertNull($this->userRepository->findByEmail($email));
        $this->assertNull($this->findStoredCredential($authenticator->credentialId()));
    }
}
