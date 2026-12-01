<?php

declare(strict_types=1);

namespace App\Tests\Integration\Auth;

use App\User\Application\Provider\AccountLockoutProviderInterface;
use Symfony\Component\HttpFoundation\Response;

final class PasskeyAccountLockoutIntegrationTest extends PasskeyWebauthnRestTestCase
{
    public function testLockedAccountCannotSignInWithPasskey(): void
    {
        $user = $this->createUser();
        $authenticator = $this->createAuthenticator();
        $this->registerPasskey($user, $authenticator, 1);
        $lockout = $this->lockoutProvider();
        $this->lockAccount($lockout, $user->getEmail());

        try {
            $response = $this->completeSignIn($user, $authenticator, 2);
        } finally {
            $lockout->clearFailures($user->getEmail());
        }

        $this->assertLockedOut($response);
        $this->assertNull(
            $this->requireStoredCredential($authenticator->credentialId())->getLastUsedAt()
        );
    }

    public function testUnlockedAccountSignsInWithPasskey(): void
    {
        $user = $this->createUser();
        $authenticator = $this->createAuthenticator();
        $this->registerPasskey($user, $authenticator, 1);

        $response = $this->completeSignIn($user, $authenticator, 2);

        $this->assertSame(
            Response::HTTP_OK,
            $response['response']->getStatusCode(),
            (string) $response['response']->getContent()
        );
    }

    /**
     * @param array{response: Response} $response
     */
    private function assertLockedOut(array $response): void
    {
        $this->assertSame(
            Response::HTTP_LOCKED,
            $response['response']->getStatusCode(),
            (string) $response['response']->getContent()
        );
        $this->assertSame(
            (string) AccountLockoutProviderInterface::LOCKOUT_SECONDS,
            $response['response']->headers->get('Retry-After')
        );
    }

    private function lockoutProvider(): AccountLockoutProviderInterface
    {
        return $this->container->get('test.account_lockout_provider');
    }

    private function lockAccount(AccountLockoutProviderInterface $lockout, string $email): void
    {
        for ($attempt = 0; $attempt < AccountLockoutProviderInterface::MAX_ATTEMPTS; ++$attempt) {
            $lockout->recordFailure($email);
        }

        $this->assertTrue($lockout->isLocked($email));
    }
}
