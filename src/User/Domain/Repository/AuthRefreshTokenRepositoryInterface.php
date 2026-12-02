<?php

declare(strict_types=1);

namespace App\User\Domain\Repository;

use App\User\Domain\Entity\AuthRefreshToken;
use DateTimeImmutable;

interface AuthRefreshTokenRepositoryInterface
{
    public function save(AuthRefreshToken $authRefreshToken): void;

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
     * EXCEPT the one with id $exceptTokenId as rotated and grace-used, so any
     * later presentation of it is theft.
     *
     * Callers must save the new token first and supersede the others after:
     * the last supersede to run leaves only its own token active and any token
     * inserted before it is superseded, so at most one active token remains
     * once every overlapping issuance has finished its supersede (two are
     * briefly active in between). Under true concurrency both tokens may end up
     * superseded, which fails closed (theft detection) instead of forking.
     */
    public function supersedeActiveBySessionId(
        string $sessionId,
        string $exceptTokenId,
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
