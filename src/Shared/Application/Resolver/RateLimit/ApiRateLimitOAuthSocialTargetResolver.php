<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

final readonly class ApiRateLimitOAuthSocialTargetResolver
{
    private const LIMITED_METHODS = ['GET', 'HEAD'];
    private const INITIATE_PATTERN = '#^/api/auth/social/[^/]+$#';
    private const CALLBACK_PATTERN = '#^/api/auth/social/[^/]+/callback$#';

    public function __construct(
        private ApiRateLimitPathResolver $pathResolver,
    ) {
    }

    /**
     * @return array{name: 'oauth_social_callback'|'oauth_social_initiate', key: string}|null
     */
    public function resolve(Request $request): ?array
    {
        if (!in_array(strtoupper($request->getMethod()), self::LIMITED_METHODS, true)) {
            return null;
        }

        $path = $this->pathResolver->resolve($request);
        $targetName = match (true) {
            preg_match(self::CALLBACK_PATTERN, $path) === 1 => 'oauth_social_callback',
            preg_match(self::INITIATE_PATTERN, $path) === 1 => 'oauth_social_initiate',
            default => null,
        };

        if ($targetName === null) {
            return null;
        }

        return [
            'name' => $targetName,
            'key' => $this->buildIpKey($request),
        ];
    }

    private function buildIpKey(Request $request): string
    {
        $ipAddress = $request->getClientIp() ?? '0.0.0.0';
        return sprintf('ip:%s', $ipAddress);
    }
}
