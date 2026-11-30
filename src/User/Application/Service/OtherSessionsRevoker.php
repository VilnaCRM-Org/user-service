<?php

declare(strict_types=1);

namespace App\User\Application\Service;

use App\User\Domain\Event\AllSessionsRevokedEvent;
use App\User\Domain\Factory\Event\SessionRevocationEventFactoryInterface;
use App\User\Domain\Repository\AuthRefreshTokenRepositoryInterface;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;

/**
 * Revokes every active session of a user except the current one, together
 * with the refresh tokens of the revoked sessions.
 */
final readonly class OtherSessionsRevoker
{
    public function __construct(
        private AuthSessionRepositoryInterface $authSessionRepository,
        private AuthRefreshTokenRepositoryInterface $authRefreshTokenRepository,
        private SessionRevocationEventFactoryInterface $sessionRevocationEventFactory,
    ) {
    }

    public function revoke(
        string $userId,
        string $currentSessionId,
        string $reason,
        string $eventId
    ): AllSessionsRevokedEvent {
        $revokedCount = 0;

        foreach ($this->authSessionRepository->findByUserId($userId) as $session) {
            if ($session->isRevoked() || $session->getId() === $currentSessionId) {
                continue;
            }

            $session->revoke();
            $this->authSessionRepository->save($session);
            $this->revokeActiveRefreshTokens($session->getId());

            ++$revokedCount;
        }

        return $this->sessionRevocationEventFactory->createAllSessionsRevoked(
            $userId,
            $reason,
            $revokedCount,
            $eventId
        );
    }

    private function revokeActiveRefreshTokens(string $sessionId): void
    {
        foreach ($this->authRefreshTokenRepository->findBySessionId($sessionId) as $refreshToken) {
            if ($refreshToken->isRevoked()) {
                continue;
            }

            $refreshToken->revoke();
            $this->authRefreshTokenRepository->save($refreshToken);
        }
    }
}
