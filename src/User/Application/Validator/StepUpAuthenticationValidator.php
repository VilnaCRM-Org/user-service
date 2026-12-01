<?php

declare(strict_types=1);

namespace App\User\Application\Validator;

use App\Shared\Application\Provider\CurrentTimestampProviderInterface;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Entity\User;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;

/**
 * Step-up checks for sensitive account changes: a sign-in no older than the
 * sudo-mode window, and a second factor when the account has one enabled.
 */
final readonly class StepUpAuthenticationValidator
{
    public const SUDO_MODE_TTL_SECONDS = 300;

    public function __construct(
        private AuthSessionRepositoryInterface $authSessionRepository,
        private CurrentTimestampProviderInterface $currentTimestampProvider,
        private TwoFactorCodeValidatorInterface $twoFactorCodeValidator,
    ) {
    }

    public function assertRecentSignIn(string $sessionId): void
    {
        $session = $this->authSessionRepository->findById($sessionId);
        if (!$session instanceof AuthSession || $this->isExpired($session)) {
            throw new AccessDeniedHttpException(
                User::TWO_FACTOR_REAUTH_REQUIRED_MESSAGE
            );
        }
    }

    public function assertSecondFactor(UserInterface $user, ?string $twoFactorCode): void
    {
        if (!$user->isTwoFactorEnabled()) {
            return;
        }

        if ($twoFactorCode === null || $twoFactorCode === '') {
            throw new AccessDeniedHttpException('Two-factor code required.');
        }

        if (!$user instanceof User) {
            throw new AccessDeniedHttpException('Two-factor code required.');
        }

        $this->twoFactorCodeValidator->verifyAndConsumeOrFail($user, $twoFactorCode);
    }

    public function assertStepUp(
        UserInterface $user,
        string $sessionId,
        ?string $twoFactorCode
    ): void {
        $this->assertRecentSignIn($sessionId);
        $this->assertSecondFactor($user, $twoFactorCode);
    }

    private function isExpired(AuthSession $session): bool
    {
        return $session->getCreatedAt()->getTimestamp() + self::SUDO_MODE_TTL_SECONDS
            < $this->currentTimestampProvider->currentTimestamp();
    }
}
