<?php

declare(strict_types=1);

namespace App\Tests\Memory\Rest;

use App\Tests\Shared\Auth\Support\SoftwarePasskeyAuthenticator;
use Symfony\Component\HttpFoundation\Response;

#[\PHPUnit\Framework\Attributes\Group('memory')]
#[\PHPUnit\Framework\Attributes\Group('memory-rest')]
final class PasskeyCompletionMemoryTest extends RestMemoryWebTestCase
{
    public function testPasskeySignupCompleteScenarioReusesSameKernelAcrossRepeatedRequests(): void
    {
        $this->runRepeatedRestScenario('passkeySignupComplete', function (): void {
            $body = $this->completeSignup(
                $this->uniqueEmail('memory-rest-passkey-signup-complete'),
                new SoftwarePasskeyAuthenticator()
            );

            self::assertIsString($body['access_token'] ?? null);
            self::assertIsString($body['refresh_token'] ?? null);
        });
    }

    public function testPasskeySigninCompleteScenarioReusesSameKernelAcrossRepeatedRequests(): void
    {
        $this->runRepeatedRestScenario('passkeySigninComplete', function (): void {
            $body = $this->completeSignin();

            self::assertIsString($body['access_token'] ?? null);
            self::assertIsString($body['refresh_token'] ?? null);
        });
    }

    /**
     * @return array<string, array|bool|float|int|string|null>
     */
    private function completeSignin(): array
    {
        $email = $this->uniqueEmail('memory-rest-passkey-signin-complete');
        $authenticator = new SoftwarePasskeyAuthenticator();
        $this->completeSignup($email, $authenticator);
        $user = $this->userRepository()->findByEmail($email);
        self::assertNotNull($user);
        $options = $this->requestOptions('/api/passkeys/signin/options', [
            'email' => $email,
            'rememberMe' => false,
        ]);

        return $this->submitSigninAssertion($options, $authenticator, $user->getId());
    }

    /**
     * @param array{
     *     challengeId: string,
     *     publicKey: array<string, array|bool|float|int|string|null>
     * } $options
     *
     * @return array<string, array|bool|float|int|string|null>
     */
    private function submitSigninAssertion(
        array $options,
        SoftwarePasskeyAuthenticator $authenticator,
        string $userId
    ): array {
        ['response' => $response, 'body' => $body] = $this->requestJson(
            'POST',
            '/api/passkeys/signin/complete',
            [
                'challengeId' => $options['challengeId'],
                'credential' => $authenticator->createAssertionCredential(
                    $options['publicKey'],
                    1,
                    $userId
                ),
            ]
        );

        self::assertSame(Response::HTTP_OK, $response->getStatusCode());

        return $body;
    }

    /**
     * @return array<string, array|bool|float|int|string|null>
     */
    private function completeSignup(
        string $email,
        SoftwarePasskeyAuthenticator $authenticator
    ): array {
        $options = $this->requestOptions('/api/passkeys/signup/options', [
            'email' => $email,
            'initials' => strtoupper($this->faker->lexify('??')),
            'displayName' => $this->faker->name(),
        ]);

        ['response' => $response, 'body' => $body] = $this->requestJson(
            'POST',
            '/api/passkeys/signup/complete',
            [
                'challengeId' => $options['challengeId'],
                'credential' => $authenticator->createRegistrationCredential(
                    $options['publicKey']
                ),
                'label' => 'Memory authenticator',
            ]
        );

        self::assertSame(Response::HTTP_OK, $response->getStatusCode());

        return $body;
    }

    /**
     * @param array<string, array|bool|float|int|string|null> $payload
     *
     * @return array{
     *     challengeId: string,
     *     publicKey: array<string, array|bool|float|int|string|null>
     * }
     */
    private function requestOptions(string $uri, array $payload): array
    {
        ['response' => $response, 'body' => $body] = $this->requestJson('POST', $uri, $payload);

        self::assertSame(Response::HTTP_OK, $response->getStatusCode());
        self::assertIsString($body['challenge_id'] ?? null);
        self::assertIsArray($body['public_key'] ?? null);

        return [
            'challengeId' => $body['challenge_id'],
            'publicKey' => $body['public_key'],
        ];
    }
}
