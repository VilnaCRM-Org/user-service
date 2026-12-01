<?php

declare(strict_types=1);

namespace App\Tests\Memory\GraphQL;

use App\Tests\Shared\Auth\Support\SoftwarePasskeyAuthenticator;
use PHPUnit\Framework\Attributes\Group;
use Symfony\Bundle\FrameworkBundle\KernelBrowser;

#[Group('memory')]
#[Group('memory-graphql')]
final class GraphQLPasskeyMemoryTest extends GraphQLMemoryWebTestCase
{
    private const AUTH_SELECTION =
        'success twoFactorEnabled accessToken refreshToken pendingSessionId credentialId';

    public function testPasskeySignUpCompleteStaysStableAcrossRepeatedRequests(): void
    {
        $this->runRepeatedGraphQlScenario(
            'graphQLPasskeySignUpComplete',
            function (KernelBrowser $client, int $iteration): void {
                $payload = $this->completeSignUp(
                    $client,
                    $this->uniqueEmail('memory-graphql-passkey-signup', $iteration),
                    new SoftwarePasskeyAuthenticator()
                );

                $this->assertAuthenticationIssued($payload);
            },
        );
    }

    public function testPasskeySignInCompleteStaysStableAcrossRepeatedRequests(): void
    {
        $this->runRepeatedGraphQlScenario(
            'graphQLPasskeySignInComplete',
            function (KernelBrowser $client, int $iteration): void {
                $payload = $this->completeSignIn($client, $iteration);

                $this->assertAuthenticationIssued($payload);
            },
        );
    }

    /**
     * @return array<string, array|bool|float|int|string|null>
     */
    private function completeSignIn(KernelBrowser $client, int $iteration): array
    {
        $email = $this->uniqueEmail('memory-graphql-passkey-signin', $iteration);
        $authenticator = new SoftwarePasskeyAuthenticator();
        $this->completeSignUp($client, $email, $authenticator);
        $user = $this->userRepository->findByEmail($email);
        $this->assertNotNull($user);
        $options = $this->startOptions(
            $client,
            'passkeySignInOptionsUser',
            'passkeySignInOptionsUserInput',
            ['email' => $email, 'rememberMe' => false]
        );

        return $this->submitSignInAssertion($client, $options, $authenticator, $user->getId());
    }

    /**
     * @param array{
     *     challengeId: string,
     *     publicKey: array<string, array|bool|float|int|string|null>
     * } $options
     *
     * @return array<string, array|bool|float|int|string|null>
     */
    private function submitSignInAssertion(
        KernelBrowser $client,
        array $options,
        SoftwarePasskeyAuthenticator $authenticator,
        string $userId
    ): array {
        return $this->executePasskeyMutation(
            $client,
            'passkeySignInCompleteUser',
            'passkeySignInCompleteUserInput',
            self::AUTH_SELECTION,
            [
                'challengeId' => $options['challengeId'],
                'credential' => $authenticator->createAssertionCredential(
                    $options['publicKey'],
                    1,
                    $userId
                ),
            ]
        );
    }

    /**
     * @return array<string, array|bool|float|int|string|null>
     */
    private function completeSignUp(
        KernelBrowser $client,
        string $email,
        SoftwarePasskeyAuthenticator $authenticator
    ): array {
        $options = $this->startSignUpOptions($client, $email);

        return $this->executePasskeyMutation(
            $client,
            'passkeySignUpCompleteUser',
            'passkeySignUpCompleteUserInput',
            self::AUTH_SELECTION,
            [
                'challengeId' => $options['challengeId'],
                'credential' => $authenticator->createRegistrationCredential(
                    $options['publicKey']
                ),
                'label' => 'Memory authenticator',
                'rememberMe' => false,
            ]
        );
    }

    /**
     * @return array{
     *     challengeId: string,
     *     publicKey: array<string, array|bool|float|int|string|null>
     * }
     */
    private function startSignUpOptions(KernelBrowser $client, string $email): array
    {
        return $this->startOptions(
            $client,
            'passkeySignUpOptionsUser',
            'passkeySignUpOptionsUserInput',
            [
                'email' => $email,
                'initials' => strtoupper($this->faker->lexify('??')),
                'displayName' => $this->faker->name(),
            ]
        );
    }

    /**
     * @param array<string, array|bool|float|int|string|null> $input
     *
     * @return array{
     *     challengeId: string,
     *     publicKey: array<string, array|bool|float|int|string|null>
     * }
     */
    private function startOptions(
        KernelBrowser $client,
        string $field,
        string $inputType,
        array $input
    ): array {
        $payload = $this->executePasskeyMutation(
            $client,
            $field,
            $inputType,
            'success challengeId publicKey',
            $input
        );
        $challengeId = $payload['challengeId'] ?? null;
        $publicKey = $payload['publicKey'] ?? null;
        $this->assertIsString($challengeId);
        $this->assertIsArray($publicKey);

        return ['challengeId' => $challengeId, 'publicKey' => $publicKey];
    }

    /**
     * @param array<string, array|bool|float|int|string|null> $input
     *
     * @return array<string, array|bool|float|int|string|null>
     */
    private function executePasskeyMutation(
        KernelBrowser $client,
        string $field,
        string $inputType,
        string $selectionSet,
        array $input
    ): array {
        $query = sprintf(
            'mutation Passkey($input: %s!) { %s(input: $input) { user { %s } } }',
            $inputType,
            $field,
            $selectionSet
        );

        return $this->extractGraphQlUserPayload(
            $this->executeGraphQlWithVariables($client, $query, ['input' => $input]),
            $field
        );
    }

    /**
     * @param array<string, array|bool|float|int|string|null> $payload
     */
    private function assertAuthenticationIssued(array $payload): void
    {
        $this->assertTrue($payload['success'] ?? false);
        $this->assertIsString($payload['accessToken'] ?? null);
        $this->assertNotSame('', $payload['accessToken'] ?? null);
        $this->assertIsString($payload['refreshToken'] ?? null);
        $this->assertNotSame('', $payload['refreshToken'] ?? null);
    }
}
