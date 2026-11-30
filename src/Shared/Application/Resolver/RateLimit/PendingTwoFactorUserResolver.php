<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;

/**
 * Finds the users behind the pending 2FA sessions of one GraphQL request, so that
 * `completeTwoFactorUser` can also be throttled per user.
 *
 * Every distinct session costs one repository read. The caller runs this only after the
 * request consumed one `twofa_verification_ip` token per occurrence, so the reads of an
 * admitted request never exceed the tokens it paid, and repeated session ids are read once.
 *
 * Security: CWE-799 - GraphQL endpoint bypasses per-endpoint rate limiters (#550).
 */
final readonly class PendingTwoFactorUserResolver
{
    public function __construct(
        private ?PendingTwoFactorRepositoryInterface $pendingTwoFactorRepository = null,
    ) {
    }

    /**
     * @param list<string> $pendingSessionIds one entry per completeTwoFactorUser occurrence
     *
     * @return array<string, string> user id by pending session id; unknown sessions are absent
     */
    public function resolve(array $pendingSessionIds): array
    {
        if ($pendingSessionIds === [] || $this->pendingTwoFactorRepository === null) {
            return [];
        }

        $userIds = [];
        foreach (array_unique($pendingSessionIds) as $pendingSessionId) {
            $userId = $this->pendingTwoFactorRepository->findById($pendingSessionId)?->getUserId();
            if (is_string($userId) && $userId !== '') {
                $userIds[$pendingSessionId] = $userId;
            }
        }

        return $userIds;
    }
}
