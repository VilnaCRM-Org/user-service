<?php

declare(strict_types=1);

namespace App\Tests\Integration\Auth;

use App\Tests\Shared\Auth\Support\SoftwarePasskeyAuthenticator;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use Doctrine\ODM\MongoDB\DocumentManager;

/**
 * Runs the real WebAuthn verification through the GraphQL passkey mutations.
 *
 * @phpstan-type GraphQlMap array<string, array|bool|float|int|string|null>
 *
 * @psalm-type GraphQlMap = array<string, array|bool|float|int|string|null>
 */
final class PasskeyGraphQLWebauthnIntegrationTest extends PasskeyGraphQLAuthIntegrationTestCase
{
    private const AUTH_SELECTION =
        'success twoFactorEnabled accessToken refreshToken pendingSessionId credentialId';
    private const INVALID_CREDENTIAL = 'Invalid passkey credential.';

    public function testSignUpCompleteMutationVerifiesRealAttestation(): void
    {
        $email = strtolower($this->faker->unique()->safeEmail());
        $authenticator = $this->createAuthenticator();

        $response = $this->completeSignUp($email, $authenticator);

        $payload = $this->requireUserPayload($response['body'], 'passkeySignUpCompleteUser');
        $this->assertTrue($payload['success'] ?? false);
        $this->assertFalse($payload['twoFactorEnabled'] ?? true);
        $this->requireStringField($payload, 'accessToken');
        $this->requireStringField($payload, 'refreshToken');
        $user = $this->userRepository()->findByEmail($email);
        $this->assertNotNull($user);
        $this->assertSame(
            $user->getId(),
            $this->requireStoredCredential($authenticator->credentialId())->getUserId()
        );
    }

    public function testRegistrationCompleteMutationVerifiesRealAttestation(): void
    {
        $user = $this->createUserWithPassword();
        $authenticator = $this->createAuthenticator();

        $payload = $this->requireUserPayload(
            $this->completeRegistration($user, $authenticator, 0)['body'],
            'passkeyRegistrationCompleteUser'
        );

        $this->assertTrue($payload['success'] ?? false);
        $this->assertSame($authenticator->credentialId(), $payload['credentialId'] ?? null);
        $this->assertSame(
            $user->getId(),
            $this->requireStoredCredential($authenticator->credentialId())->getUserId()
        );
    }

    public function testSignInCompleteMutationVerifiesRealAssertionAndRecordsUsage(): void
    {
        $user = $this->createUserWithPassword();
        $authenticator = $this->createAuthenticator();
        $this->completeRegistration($user, $authenticator, 1);

        $response = $this->completeSignIn($user, $authenticator, 2);

        $payload = $this->requireUserPayload($response['body'], 'passkeySignInCompleteUser');
        $this->assertTrue($payload['success'] ?? false);
        $this->assertFalse($payload['twoFactorEnabled'] ?? true);
        $this->requireStringField($payload, 'accessToken');
        $this->requireStringField($payload, 'refreshToken');
        $this->assertNotNull(
            $this->requireStoredCredential($authenticator->credentialId())->getLastUsedAt()
        );
    }

    public function testSignInCompleteMutationRejectsWrongOrigin(): void
    {
        $user = $this->createUserWithPassword();
        $authenticator = $this->createAuthenticator();
        $this->completeRegistration($user, $authenticator, 1);

        $response = $this->completeSignIn(
            $user,
            $authenticator->withOrigin('https://evil.example'),
            2
        );

        $this->assertGraphQlErrorsContain($response['body'], self::INVALID_CREDENTIAL);
        $this->assertNoAuthResultPayloadValues($response['body'], 'passkeySignInCompleteUser');
        $this->assertNull(
            $this->requireStoredCredential($authenticator->credentialId())->getLastUsedAt()
        );
    }

    public function testSignInCompleteMutationRejectsCounterRegression(): void
    {
        $user = $this->createUserWithPassword();
        $authenticator = $this->createAuthenticator();
        $this->completeRegistration($user, $authenticator, 5);

        $response = $this->completeSignIn($user, $authenticator, 3);

        $this->assertGraphQlErrorsContain($response['body'], self::INVALID_CREDENTIAL);
        $this->assertNoAuthResultPayloadValues($response['body'], 'passkeySignInCompleteUser');
        $this->assertNull(
            $this->requireStoredCredential($authenticator->credentialId())->getLastUsedAt()
        );
    }

    private function createAuthenticator(): SoftwarePasskeyAuthenticator
    {
        return new SoftwarePasskeyAuthenticator('localhost', 'http://localhost');
    }

    /**
     * @return array{response: \Symfony\Component\HttpFoundation\Response, body: GraphQlMap}
     */
    private function completeSignUp(
        string $email,
        SoftwarePasskeyAuthenticator $authenticator
    ): array {
        $options = $this->startSignUp($email);

        return $this->executePasskeyMutation(
            'passkeySignUpCompleteUser',
            'passkeySignUpCompleteUserInput',
            self::AUTH_SELECTION,
            [
                'challengeId' => $this->requireStringField($options, 'challengeId'),
                'credential' => $authenticator->createRegistrationCredential(
                    $this->requirePublicKey($options)
                ),
                'label' => 'Software authenticator',
                'rememberMe' => true,
            ]
        );
    }

    /**
     * @return array{response: \Symfony\Component\HttpFoundation\Response, body: GraphQlMap}
     */
    private function completeRegistration(
        User $user,
        SoftwarePasskeyAuthenticator $authenticator,
        int $signCount
    ): array {
        $headers = $this->createAuthenticatedHeaders($user->getId());
        $options = $this->startRegistration($headers);

        return $this->executePasskeyMutation(
            'passkeyRegistrationCompleteUser',
            'passkeyRegistrationCompleteUserInput',
            self::AUTH_SELECTION,
            [
                'challengeId' => $this->requireStringField($options, 'challengeId'),
                'credential' => $authenticator->createRegistrationCredential(
                    $this->requirePublicKey($options),
                    $signCount
                ),
                'label' => 'Software authenticator',
            ],
            $headers
        );
    }

    /**
     * @return array{response: \Symfony\Component\HttpFoundation\Response, body: GraphQlMap}
     */
    private function completeSignIn(
        User $user,
        SoftwarePasskeyAuthenticator $authenticator,
        int $signCount
    ): array {
        $options = $this->requireUserPayload(
            $this->executeSignInOptionsMutation($user->getEmail())['body'],
            'passkeySignInOptionsUser'
        );

        return $this->executePasskeyMutation(
            'passkeySignInCompleteUser',
            'passkeySignInCompleteUserInput',
            self::AUTH_SELECTION,
            [
                'challengeId' => $this->requireStringField($options, 'challengeId'),
                'credential' => $authenticator->createAssertionCredential(
                    $this->requirePublicKey($options),
                    $signCount,
                    $user->getId()
                ),
            ]
        );
    }

    /**
     * @return GraphQlMap
     */
    private function startSignUp(string $email): array
    {
        return $this->requireUserPayload(
            $this->executePasskeyMutation(
                'passkeySignUpOptionsUser',
                'passkeySignUpOptionsUserInput',
                'success challengeId publicKey',
                ['email' => $email, 'initials' => 'PK', 'displayName' => 'Passkey GraphQL']
            )['body'],
            'passkeySignUpOptionsUser'
        );
    }

    /**
     * @param array<string, string> $headers
     *
     * @return GraphQlMap
     */
    private function startRegistration(array $headers): array
    {
        return $this->requireUserPayload(
            $this->executePasskeyMutation(
                'passkeyRegistrationOptionsUser',
                'passkeyRegistrationOptionsUserInput',
                'success challengeId publicKey',
                [],
                $headers
            )['body'],
            'passkeyRegistrationOptionsUser'
        );
    }

    private function requireStoredCredential(string $credentialId): PasskeyCredential
    {
        $this->container->get(DocumentManager::class)->clear();
        $credential = $this->container
            ->get(PasskeyCredentialRepositoryInterface::class)
            ->findByCredentialId($credentialId);
        $this->assertInstanceOf(PasskeyCredential::class, $credential);

        return $credential;
    }

    private function userRepository(): UserRepositoryInterface
    {
        return $this->container->get(UserRepositoryInterface::class);
    }
}
