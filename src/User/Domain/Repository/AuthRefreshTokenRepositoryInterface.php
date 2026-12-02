<?php

declare(strict_types=1);

namespace App\User\Domain\Repository;

use App\User\Domain\Entity\AuthRefreshToken;
use DateTimeImmutable;

interface AuthRefreshTokenRepositoryInterface
{
    public function save(AuthRefreshToken $authRefreshToken): void;

    public function findById(string $id): ?AuthRefreshToken;

    public function findByTokenHash(string $tokenHash): ?AuthRefreshToken;

    public function findByPlainToken(string $plainToken): ?AuthRefreshToken;

    /**
     * @return list<AuthRefreshToken>
     */
    public function findBySessionId(string $sessionId): array;

    public function delete(AuthRefreshToken $authRefreshToken): void;

    /**
     * Revoke all refresh tokens for a specific session.
     * Sets revokedAt timestamp on all tokens.
     */
    public function revokeBySessionId(string $sessionId): void;

    /**
     * Enforce "at most one active refresh token per session".
     * Marks every still-active token of the session (not rotated, not revoked)
     * as rotated and grace-used, so any later presentation of it is theft.
     */
    public function supersedeActiveBySessionId(
        string $sessionId,
        DateTimeImmutable $supersededAt
    ): void;

    public function markAsRotatedIfActive(
        string $tokenHash,
        DateTimeImmutable $rotatedAt
    ): bool;

    public function markGraceUsedIfEligible(
        string $tokenHash,
        DateTimeImmutable $graceWindowStartedAt,
        DateTimeImmutable $currentTime
    ): bool;
}
