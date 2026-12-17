<?php

declare(strict_types=1);

namespace App\Tests\Integration\Auth;

use PHPUnit\Framework\Attributes\DataProvider;
use Symfony\Component\HttpFoundation\Response;

final class PasskeyWebauthnSignInIntegrationTest extends PasskeyWebauthnRestTestCase
{
    private const REGISTERED_COUNTER = 5;

    public function testSignInCompleteVerifiesRealAssertionAndRecordsUsage(): void
    {
        $user = $this->createUser();
        $authenticator = $this->createAuthenticator();
        $this->registerPasskey($user, $authenticator, 1);
        $before = $this->requireStoredCredential($authenticator->credentialId());
        $previousRecord = $before->getCredentialRecord();

        $response = $this->completeSignIn($user, $authenticator, 2);

        $this->assertSame(
            Response::HTTP_OK,
            $response['response']->getStatusCode(),
            (string) $response['response']->getContent()
        );
        $this->assertFalse($response['body']['2fa_enabled'] ?? true);
        $this->assertNotSame('', $this->requireStringKey($response['body'], 'access_token'));
        $this->assertNotSame('', $this->requireStringKey($response['body'], 'refresh_token'));

        $after = $this->requireStoredCredential($authenticator->credentialId());
        $this->assertNotNull($after->getLastUsedAt());
        $this->assertNotSame($previousRecord, $after->getCredentialRecord());
        $this->assertCount(1, $this->signInPublisher->signedInEvents());
        $this->assertSame($user->getId(), $this->signInPublisher->signedInEvents()[0]['userId']);
        $this->assertSame([], $this->signInPublisher->failedEvents());
    }

    public function testSignInCompleteReturnsPendingSessionForTwoFactorUser(): void
    {
        $user = $this->createTwoFactorUser();
        $authenticator = $this->createAuthenticator();
        $this->registerPasskey($user, $authenticator, 1);

        $response = $this->completeSignIn($user, $authenticator, 2);

        $this->assertSame(Response::HTTP_OK, $response['response']->getStatusCode());
        $this->assertTrue($response['body']['2fa_enabled'] ?? false);
        $this->assertNotSame('', $this->requireStringKey($response['body'], 'pending_session_id'));
        $this->assertArrayNotHasKey('access_token', $response['body']);
        $this->assertArrayNotHasKey('refresh_token', $response['body']);
        $this->assertNotNull(
            $this->requireStoredCredential($authenticator->credentialId())->getLastUsedAt()
        );
        $this->assertSame([], $this->signInPublisher->signedInEvents());
    }

    /**
     * @return array<string, array{string, int}>
     */
    public static function rejectedAssertionProvider(): array
    {
        return [
            'wrong origin' => ['origin', self::REGISTERED_COUNTER + 1],
            'wrong rp id hash' => ['rp_id', self::REGISTERED_COUNTER + 1],
            'user verification flag not set' => ['user_verification', self::REGISTERED_COUNTER + 1],
            'bad signature' => ['signature', self::REGISTERED_COUNTER + 1],
            'counter regression' => ['none', self::REGISTERED_COUNTER - 2],
        ];
    }

    #[DataProvider('rejectedAssertionProvider')]
    public function testSignInCompleteRejectsInvalidAssertion(string $case, int $signCount): void
    {
        $user = $this->createUser();
        $authenticator = $this->createAuthenticator();
        $this->registerPasskey($user, $authenticator, self::REGISTERED_COUNTER);
        $previousRecord = $this->requireStoredCredential(
            $authenticator->credentialId()
        )->getCredentialRecord();

        $response = $this->completeSignIn($user, $this->tamper($authenticator, $case), $signCount);

        $this->assertInvalidCredentialResponse($response);
        $this->assertArrayNotHasKey('access_token', $response['body']);
        $stored = $this->requireStoredCredential($authenticator->credentialId());
        $this->assertNull($stored->getLastUsedAt());
        $this->assertSame($previousRecord, $stored->getCredentialRecord());
        $this->assertSame([], $this->signInPublisher->signedInEvents());
        $this->assertSame('invalid_passkey', $this->signInPublisher->failedEvents()[0]['reason']);
    }
}
