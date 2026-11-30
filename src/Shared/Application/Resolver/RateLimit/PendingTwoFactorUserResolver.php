<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use Symfony\Component\RateLimiter\RateLimiterFactory;

/**
 * Finds the users behind the pending 2FA sessions of one GraphQL request, so that
 * `completeTwoFactorUser` can also be throttled per user.
 *
 * Every session costs a repository read, so the reads are bounded by the budget that
 * `twofa_verification_ip` has left for the request IP (a peek, nothing is consumed):
 * a request carrying more occurrences than that budget is rejected by the IP limiter
 * anyway and runs no read; with an exhausted budget no read happens at all. Whenever
 * a request can still execute, every session in it has been resolved, so the per-user
 * limit is never skipped, whatever TWOFA_VERIFICATION_IP_RATE_LIMIT_MAX_REQUESTS is.
 *
 * Security: CWE-799 - GraphQL endpoint bypasses per-endpoint rate limiters (#550).
 */
final readonly class PendingTwoFactorUserResolver
{
    public function __construct(
        private RateLimiterFactory $ipLimiterFactory,
        private ?PendingTwoFactorRepositoryInterface $pendingTwoFactorRepository = null,
    ) {
    }

    /**
     * @param list<string> $pendingSessionIds one entry per completeTwoFactorUser occurrence
     *
     * @return array<string, string> user id by pending session id; unknown sessions are absent
     */
    public function resolve(string $ipKey, array $pendingSessionIds): array
    {
        if ($pendingSessionIds === [] || $this->pendingTwoFactorRepository === null) {
            return [];
        }

        $budget = $this->ipLimiterFactory->create($ipKey)->consume(0)->getRemainingTokens();
        if (count($pendingSessionIds) > $budget) {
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
