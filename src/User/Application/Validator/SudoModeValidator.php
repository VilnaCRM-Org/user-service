<?php

declare(strict_types=1);

namespace App\User\Application\Validator;

use App\Shared\Application\Provider\CurrentTimestampProviderInterface;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;

/**
 * Requires a recent sign-in ("sudo mode") before a sensitive account change.
 *
 * The window matches the one of recovery-code regeneration: the session must
 * have been created within the last five minutes.
 */
final readonly class SudoModeValidator
{
    private const SUDO_MODE_TTL_SECONDS = 300;

    public function __construct(
        private AuthSessionRepositoryInterface $authSessionRepository,
        private CurrentTimestampProviderInterface $currentTimestampProvider,
    ) {
    }

    public function assertRecentAuthentication(string $sessionId): void
    {
        $session = $this->authSessionRepository->findById($sessionId);
        if (!$session instanceof AuthSession || $this->isExpired($session)) {
            throw new AccessDeniedHttpException('Re-authentication required.');
        }
    }

    private function isExpired(AuthSession $session): bool
    {
        $expiresAt = $session->getCreatedAt()->getTimestamp()
            + self::SUDO_MODE_TTL_SECONDS;

        return $expiresAt < $this->currentTimestampProvider->currentTimestamp();
    }
}
