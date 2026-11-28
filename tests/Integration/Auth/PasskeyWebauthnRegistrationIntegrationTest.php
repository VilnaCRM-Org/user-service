<?php

declare(strict_types=1);

namespace App\Tests\Integration\Auth;

use PHPUnit\Framework\Attributes\DataProvider;
use Symfony\Component\HttpFoundation\Response;

final class PasskeyWebauthnRegistrationIntegrationTest extends PasskeyWebauthnRestTestCase
{
    public function testRegistrationCompleteVerifiesRealAttestationAndStoresCredential(): void
    {
        $user = $this->createUser();
        $authenticator = $this->createAuthenticator();

        $response = $this->completeRegistration($user, $authenticator);

        $this->assertSame(
            Response::HTTP_OK,
            $response['response']->getStatusCode(),
            (string) $response['response']->getContent()
        );
        $this->assertSame(
            $authenticator->credentialId(),
            $response['body']['credential_id'] ?? null
        );

        $stored = $this->requireStoredCredential($authenticator->credentialId());
        $this->assertSame($user->getId(), $stored->getUserId());
        $this->assertNull($stored->getLastUsedAt());
        $this->assertNotSame('', $stored->getCredentialRecord());
    }

    #[DataProvider('invalidAuthenticatorProvider')]
    public function testRegistrationCompleteRejectsInvalidAuthenticatorResponse(string $case): void
    {
        $user = $this->createUser();
        $authenticator = $this->tamper($this->createAuthenticator(), $case);

        $response = $this->completeRegistration($user, $authenticator);

        $this->assertInvalidCredentialResponse($response);
        $this->assertNull($this->findStoredCredential($authenticator->credentialId()));
    }
}
