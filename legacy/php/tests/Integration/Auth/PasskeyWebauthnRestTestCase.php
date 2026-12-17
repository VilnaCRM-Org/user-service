<?php

declare(strict_types=1);

namespace App\Tests\Integration\Auth;

use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Integration\IntegrationTestCase;
use App\Tests\Shared\Auth\Support\RecordingSignInPublisher;
use App\Tests\Shared\Auth\Support\SoftwarePasskeyAuthenticator;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\UserFactoryInterface;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use Doctrine\ODM\MongoDB\DocumentManager;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\HttpKernelInterface;
use Symfony\Component\PasswordHasher\Hasher\PasswordHasherFactoryInterface;

/**
 * Base for REST passkey tests that run the real WebAuthn verification with a
 * software authenticator against the configured relying party.
 *
 * @phpstan-type JsonBody array<string, array|bool|float|int|string|null>
 * @phpstan-type JsonResponse array{response: Response, body: JsonBody}
 *
 * @psalm-type JsonBody = array<string, array|bool|float|int|string|null>
 * @psalm-type JsonResponse = array{response: Response, body: JsonBody}
 */
abstract class PasskeyWebauthnRestTestCase extends IntegrationTestCase
{
    protected const RP_ID = 'localhost';
    protected const ORIGIN = 'http://localhost';
    protected const INVALID_CREDENTIAL_DETAIL = 'Invalid passkey credential.';

    protected RecordingSignInPublisher $signInPublisher;
    protected PasskeyCredentialRepositoryInterface $credentialRepository;
    protected UserRepositoryInterface $userRepository;
    protected DocumentManager $documentManager;

    private HttpKernelInterface $httpKernel;
    private UserFactoryInterface $userFactory;
    private PasswordHasherFactoryInterface $passwordHasherFactory;
    private UuidTransformer $uuidTransformer;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $kernel = $this->container->get('kernel');
        $this->assertInstanceOf(HttpKernelInterface::class, $kernel);
        $this->httpKernel = $kernel;
        $this->signInPublisher = $this->container->get(RecordingSignInPublisher::class);
        $this->credentialRepository = $this->container->get(
            PasskeyCredentialRepositoryInterface::class
        );
        $this->userRepository = $this->container->get(UserRepositoryInterface::class);
        $this->documentManager = $this->container->get(DocumentManager::class);
        $this->userFactory = $this->container->get(UserFactoryInterface::class);
        $this->passwordHasherFactory = $this->container->get(
            PasswordHasherFactoryInterface::class
        );
        $this->uuidTransformer = $this->container->get(UuidTransformer::class);
    }

    /**
     * @return array<string, array{string}>
     */
    public static function invalidAuthenticatorProvider(): array
    {
        return [
            'wrong origin' => ['origin'],
            'wrong rp id hash' => ['rp_id'],
            'user verification flag not set' => ['user_verification'],
        ];
    }

    protected function createAuthenticator(): SoftwarePasskeyAuthenticator
    {
        return new SoftwarePasskeyAuthenticator(self::RP_ID, self::ORIGIN);
    }

    protected function tamper(
        SoftwarePasskeyAuthenticator $authenticator,
        string $case
    ): SoftwarePasskeyAuthenticator {
        return match ($case) {
            'origin' => $authenticator->withOrigin('https://evil.example'),
            'rp_id' => $authenticator->withRpId('evil.example'),
            'user_verification' => $authenticator->withoutUserVerification(),
            'signature' => $authenticator->withInvalidSignature(),
            default => $authenticator,
        };
    }

    protected function createUser(?string $email = null): User
    {
        $plainPassword = $this->faker->password(12, 20);
        $user = $this->userFactory->create(
            $email ?? strtolower($this->faker->unique()->safeEmail()),
            strtoupper($this->faker->lexify('??')),
            $plainPassword,
            $this->uuidTransformer->transformFromString($this->faker->uuid())
        );
        $user->setPassword(
            $this->passwordHasherFactory->getPasswordHasher($user::class)
                ->hash($plainPassword, null)
        );
        $this->userRepository->save($user);

        return $user;
    }

    protected function createTwoFactorUser(): User
    {
        $user = $this->createUser();
        $user->setTwoFactorEnabled(true);
        $this->userRepository->save($user);

        return $user;
    }

    /**
     * @return array{challengeId: string, publicKey: JsonBody}
     */
    protected function startSignUp(string $email): array
    {
        return $this->extractOptions($this->requestJson('/api/passkeys/signup/options', [
            'email' => $email,
            'initials' => 'PK',
            'displayName' => 'Passkey Integration',
        ]));
    }

    /**
     * @return array{challengeId: string, publicKey: JsonBody}
     */
    protected function startRegistration(User $user): array
    {
        return $this->extractOptions($this->requestJson(
            '/api/passkeys/register/options',
            [],
            $this->createAuthenticatedHeaders($user->getId())
        ));
    }

    /**
     * @return array{challengeId: string, publicKey: JsonBody}
     */
    protected function startSignIn(string $email): array
    {
        return $this->extractOptions($this->requestJson('/api/passkeys/signin/options', [
            'email' => $email,
            'rememberMe' => true,
        ]));
    }

    /**
     * @return JsonResponse
     */
    protected function completeSignUp(
        string $email,
        SoftwarePasskeyAuthenticator $authenticator
    ): array {
        $options = $this->startSignUp($email);

        return $this->requestJson('/api/passkeys/signup/complete', [
            'challengeId' => $options['challengeId'],
            'credential' => $authenticator->createRegistrationCredential($options['publicKey']),
            'label' => 'Software authenticator',
        ]);
    }

    /**
     * @return JsonResponse
     */
    protected function completeRegistration(
        User $user,
        SoftwarePasskeyAuthenticator $authenticator,
        int $signCount = 0
    ): array {
        $options = $this->startRegistration($user);

        return $this->requestJson(
            '/api/passkeys/register/complete',
            [
                'challengeId' => $options['challengeId'],
                'credential' => $authenticator->createRegistrationCredential(
                    $options['publicKey'],
                    $signCount
                ),
                'label' => 'Software authenticator',
            ],
            $this->createAuthenticatedHeaders($user->getId())
        );
    }

    protected function registerPasskey(
        User $user,
        SoftwarePasskeyAuthenticator $authenticator,
        int $signCount
    ): void {
        $response = $this->completeRegistration($user, $authenticator, $signCount);

        $this->assertSame(
            Response::HTTP_OK,
            $response['response']->getStatusCode(),
            (string) $response['response']->getContent()
        );
    }

    /**
     * @return JsonResponse
     */
    protected function completeSignIn(
        User $user,
        SoftwarePasskeyAuthenticator $authenticator,
        int $signCount
    ): array {
        $options = $this->startSignIn($user->getEmail());

        return $this->requestJson('/api/passkeys/signin/complete', [
            'challengeId' => $options['challengeId'],
            'credential' => $authenticator->createAssertionCredential(
                $options['publicKey'],
                $signCount,
                $user->getId()
            ),
        ]);
    }

    protected function findStoredCredential(string $credentialId): ?PasskeyCredential
    {
        $this->documentManager->clear();

        return $this->credentialRepository->findByCredentialId($credentialId);
    }

    protected function requireStoredCredential(string $credentialId): PasskeyCredential
    {
        $credential = $this->findStoredCredential($credentialId);
        $this->assertInstanceOf(PasskeyCredential::class, $credential);

        return $credential;
    }

    /**
     * @param JsonResponse $response
     */
    protected function assertInvalidCredentialResponse(array $response): void
    {
        $this->assertSame(
            Response::HTTP_UNAUTHORIZED,
            $response['response']->getStatusCode(),
            (string) $response['response']->getContent()
        );
        $this->assertSame(self::INVALID_CREDENTIAL_DETAIL, $response['body']['detail'] ?? null);
    }

    /**
     * @param JsonBody $body
     */
    protected function requireStringKey(array $body, string $key): string
    {
        $value = $body[$key] ?? null;
        $this->assertIsString($value, json_encode($body, JSON_THROW_ON_ERROR));
        $this->assertNotSame('', $value);

        return $value;
    }

    /**
     * @param JsonBody $payload
     * @param array<string, string> $headers
     *
     * @return JsonResponse
     */
    protected function requestJson(string $uri, array $payload, array $headers = []): array
    {
        $response = $this->httpKernel->handle(
            Request::create(
                $uri,
                Request::METHOD_POST,
                [],
                [],
                [],
                array_merge([
                    'REMOTE_ADDR' => $this->faker->ipv4(),
                    'HTTP_ACCEPT' => 'application/json',
                    'CONTENT_TYPE' => 'application/json',
                ], $headers),
                $payload === [] ? '{}' : json_encode($payload, JSON_THROW_ON_ERROR)
            )
        );
        $decoded = json_decode((string) $response->getContent(), true);

        return ['response' => $response, 'body' => is_array($decoded) ? $decoded : []];
    }

    /**
     * @param JsonResponse $response
     *
     * @return array{challengeId: string, publicKey: JsonBody}
     */
    private function extractOptions(array $response): array
    {
        $this->assertSame(Response::HTTP_OK, $response['response']->getStatusCode());
        $publicKey = $response['body']['public_key'] ?? null;
        $this->assertIsArray($publicKey);

        return [
            'challengeId' => $this->requireStringKey($response['body'], 'challenge_id'),
            'publicKey' => $publicKey,
        ];
    }
}
