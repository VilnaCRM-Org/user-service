<?php

declare(strict_types=1);

namespace App\User\Application\Validator;

use App\Shared\Application\Normalizer\EmailNormalizer;
use App\User\Application\Provider\AccountLockoutProviderInterface;
use App\User\Infrastructure\Publisher\SignInPublisherInterface;
use Symfony\Component\HttpKernel\Exception\LockedHttpException;

/**
 * Applies the password sign-in lockout to passkey sign-in: a locked account is
 * rejected with the same 423 response and lockout event as a password attempt.
 */
final readonly class PasskeyAccountLockoutValidator
{
    private const LOCKOUT_MESSAGE = 'Account temporarily locked';

    public function __construct(
        private AccountLockoutProviderInterface $lockoutProvider,
        private SignInPublisherInterface $signInPublisher,
        private EmailNormalizer $emailNormalizer
    ) {
    }

    public function assertNotLocked(string $email): void
    {
        $normalizedEmail = $this->emailNormalizer->normalize($email);
        if (!$this->lockoutProvider->isLocked($normalizedEmail)) {
            return;
        }

        $lockoutSeconds = $this->lockoutProvider->lockoutSeconds();
        $this->signInPublisher->publishLockedOut(
            $normalizedEmail,
            $this->lockoutProvider->maxAttempts(),
            $lockoutSeconds
        );

        throw new LockedHttpException(
            self::LOCKOUT_MESSAGE,
            null,
            0,
            ['Retry-After' => (string) $lockoutSeconds]
        );
    }
}
