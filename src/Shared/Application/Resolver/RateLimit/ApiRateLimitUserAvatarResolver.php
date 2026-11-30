<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

/**
 * Throttles profile photo uploads and removals per authenticated user. The bucket is keyed by
 * the authenticated subject, not by the path id, so nobody can exhaust another user's bucket.
 */
final readonly class ApiRateLimitUserAvatarResolver
{
    private const AVATAR_PATH_PATTERN = '#^/api/users/[^/]+/avatar$#';

    public function __construct(
        private ApiRateLimitClientIdentityResolver $clientIdentityResolver,
        private ApiRateLimitPathResolver $pathResolver,
    ) {
    }

    /**
     * @return list<array{name: string, key: string}>
     */
    public function resolve(Request $request): array
    {
        if (!$this->isAvatarWrite($request)) {
            return [];
        }

        $subject = $this->clientIdentityResolver->resolveUserSubject($request);
        if ($subject === null) {
            return [];
        }

        return [['name' => 'user_avatar', 'key' => sprintf('user:%s', $subject)]];
    }

    private function isAvatarWrite(Request $request): bool
    {
        return in_array(strtoupper($request->getMethod()), ['POST', 'DELETE'], true)
            && preg_match(self::AVATAR_PATH_PATTERN, $this->pathResolver->resolve($request)) === 1;
    }
}
