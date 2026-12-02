<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserContext;

use App\Tests\Shared\Auth\Support\SoftwarePasskeyAuthenticator;
use App\User\Domain\Entity\User;
use Behat\Behat\Context\Context;
use PHPUnit\Framework\Assert;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\KernelInterface;

final class PasskeyPasswordResetContext implements Context
{
    private const RP_ID = 'localhost';
    private const ORIGIN = 'http://localhost';

    /** @var array<string, SoftwarePasskeyAuthenticator> */
    private array $authenticators = [];

    public function __construct(
        private readonly UserOperationsState $state,
        private readonly KernelInterface $kernel,
        private readonly UserContextUserManagementServices $userManagement,
    ) {
    }

    /**
     * @Given a visitor completed passkey sign-up with email :email
     */
    public function aVisitorCompletedPasskeySignUpWithEmail(string $email): void
    {
        $authenticator = new SoftwarePasskeyAuthenticator(self::RP_ID, self::ORIGIN);
        $options = $this->post('/api/passkeys/signup/options', [
            'email' => $email,
            'initials' => 'PK',
            'displayName' => 'Passkey Behat',
        ]);
        $completed = $this->post('/api/passkeys/signup/complete', [
            'challengeId' => $options['challenge_id'],
            'credential' => $authenticator->createRegistrationCredential($options['public_key']),
            'label' => 'Software authenticator',
        ]);

        Assert::assertSame(Response::HTTP_OK, $this->state->response?->getStatusCode());
        Assert::assertArrayHasKey('access_token', $completed);
        $this->authenticators[$email] = $authenticator;
    }

    /**
     * @When the visitor signs in with the passkey registered for :email
     */
    public function theVisitorSignsInWithThePasskeyRegisteredFor(string $email): void
    {
        $authenticator = $this->authenticators[$email] ?? null;
        Assert::assertInstanceOf(SoftwarePasskeyAuthenticator::class, $authenticator);
        $options = $this->post('/api/passkeys/signin/options', [
            'email' => $email,
            'rememberMe' => false,
        ]);
        $this->post('/api/passkeys/signin/complete', [
            'challengeId' => $options['challenge_id'],
            'credential' => $authenticator->createAssertionCredential(
                $options['public_key'],
                1,
                $this->requireUser($email)->getId()
            ),
        ]);
    }

    /**
     * @param array<string, array|bool|float|int|string|null> $payload
     *
     * @return array<string, array|bool|float|int|string|null>
     */
    private function post(string $uri, array $payload): array
    {
        $response = $this->kernel->handle(Request::create(
            $uri,
            Request::METHOD_POST,
            [],
            [],
            [],
            [
                'REMOTE_ADDR' => '127.0.0.1',
                'HTTP_ACCEPT' => 'application/json',
                'CONTENT_TYPE' => 'application/json',
            ],
            json_encode($payload, JSON_THROW_ON_ERROR)
        ));
        $this->state->response = $response;
        $decoded = json_decode((string) $response->getContent(), true);

        return is_array($decoded) ? $decoded : [];
    }

    private function requireUser(string $email): User
    {
        $user = $this->userManagement->userRepository->findByEmail($email);
        Assert::assertInstanceOf(User::class, $user);

        return $user;
    }
}
