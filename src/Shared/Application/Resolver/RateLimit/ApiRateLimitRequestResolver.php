<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

final readonly class ApiRateLimitRequestResolver
{
    private const PASSWORD_RESET_PATH = '/api/reset-password';
    private const PASSWORD_RESET_CONFIRM_PATH = '/api/reset-password/confirm';
    private const RECOVERY_CODES_PATH = '/api/2fa/recovery-codes';
    private const SIGNOUT_PATH = '/api/signout';
    private const SIGNOUT_ALL_PATH = '/api/signout/all';
    private const OAUTH_SOCIAL_INITIATE_PATTERN = '#^/api/auth/social/[^/]+$#';
    private const SOCIAL_LINK_START_PATTERN = '#^/api/social-identities/[^/]+/link$#';
    private const OAUTH_SOCIAL_CALLBACK_PATTERN = '#^/api/auth/social/[^/]+/callback$#';

    public function __construct(
        private ApiRateLimitClientIdentityResolver $clientIdentityResolver,
        private ApiRateLimitAuthTargetResolver $authTargetResolver,
        private ApiRateLimitGraphQlResolver $graphQlResolver,
        private ApiRateLimitUserAvatarResolver $avatarResolver,
        private ApiRateLimitPathResolver $pathResolver,
    ) {
    }

    public function supports(Request $request): bool
    {
        return str_starts_with($this->pathResolver->resolve($request), '/api/');
    }

    /**
     * @return array<string>
     *
     * @psalm-return array{name: 'global_api_anonymous'|'global_api_authenticated', key: string}
     */
    public function resolveGlobalLimiter(Request $request): array
    {
        return [
            'name' => $this->clientIdentityResolver->isAuthenticatedRequest($request)
                ? 'global_api_authenticated'
                : 'global_api_anonymous',
            'key' => $this->buildIpKey($request),
        ];
    }

    /**
     * @return list<array{name: string, key: string}>
     */
    public function resolveEndpointLimiters(Request $request): array
    {
        $path = $this->pathResolver->resolve($request);
        $method = strtoupper($request->getMethod());
        $targets = $this->resolveSingleEndpointLimiters($request, $path, $method);
        $this->appendTargets($targets, $this->resolveUserMutationLimiters($path, $method));
        $this->appendTargets(
            $targets,
            $this->resolveResendConfirmationLimiters($request, $path, $method)
        );
        $this->appendTargets(
            $targets,
            $this->resolveAuthenticatedSecurityLimiters($request, $path, $method)
        );
        $this->appendTargets($targets, $this->authTargetResolver->resolve($request));
        $this->appendTargets($targets, $this->graphQlResolver->resolve($request));
        $this->appendTargets($targets, $this->avatarResolver->resolve($request));

        return $targets;
    }

    /**
     * Targets that need a repository read; consume them only after every target of
     * resolveEndpointLimiters() was accepted.
     *
     * @return list<array{name: string, key: string}>
     */
    public function resolveDeferredEndpointLimiters(Request $request): array
    {
        return $this->graphQlResolver->resolveDeferred($request);
    }

    /**
     * @return list<array{name: string, key: string}>
     */
    private function resolveSingleEndpointLimiters(
        Request $request,
        string $path,
        string $method
    ): array {
        return array_values(array_filter([
            $this->resolveRegistrationLimiter($request, $path, $method),
            $this->resolveTokenExchangeLimiter($request, $path, $method),
            $this->resolveEmailConfirmationLimiter($request, $path, $method),
            $this->resolveUserCollectionLimiter($request, $path, $method),
            $this->resolvePasswordResetLimiter($request, $path, $method),
            $this->resolvePasswordResetConfirmLimiter($request, $path, $method),
            $this->resolveOAuthSocialLimiter($request, $path, $method),
        ]));
    }

    /**
     * @return array<string>|null
     *
     * @psalm-return array{name: 'email_confirmation', key: string}|null
     */
    private function resolveEmailConfirmationLimiter(
        Request $request,
        string $path,
        string $method
    ): ?array {
        return $this->resolveExactPathIpLimiter(
            $request,
            $path,
            $method,
            'PATCH',
            '/api/users/confirm',
            'email_confirmation'
        );
    }

    /**
     * @return array<string>|null
     *
     * @psalm-return array{name: 'password_reset_ip', key: string}|null
     */
    private function resolvePasswordResetLimiter(
        Request $request,
        string $path,
        string $method
    ): ?array {
        return $this->resolveExactPathIpLimiter(
            $request,
            $path,
            $method,
            'POST',
            self::PASSWORD_RESET_PATH,
            'password_reset_ip'
        );
    }

    /**
     * @return array<string>|null
     *
     * @psalm-return array{name: 'password_reset_confirm', key: string}|null
     */
    private function resolvePasswordResetConfirmLimiter(
        Request $request,
        string $path,
        string $method
    ): ?array {
        return $this->resolveExactPathIpLimiter(
            $request,
            $path,
            $method,
            'POST',
            self::PASSWORD_RESET_CONFIRM_PATH,
            'password_reset_confirm'
        );
    }

    /**
     * @param list<array{name: string, key: string}> $targets
     * @param list<array{name: string, key: string}> $newTargets
     */
    private function appendTargets(array &$targets, array $newTargets): void
    {
        foreach ($newTargets as $target) {
            $targets[] = $target;
        }
    }

    /**
     * @return array<array<string>>
     *
     * @psalm-return list{0?: array{name: 'user_delete'|'user_update', key: string}}
     */
    private function resolveUserMutationLimiters(
        string $path,
        string $method
    ): array {
        $userId = $this->resolveUserIdFromItemRoute($path);
        if ($userId === null) {
            return [];
        }

        if (in_array($method, ['PATCH', 'PUT'], true)) {
            return [['name' => 'user_update', 'key' => $this->buildUserKey($userId)]];
        }

        if ($method === 'DELETE') {
            return [['name' => 'user_delete', 'key' => $this->buildUserKey($userId)]];
        }

        return [];
    }

    /**
     * @return array<array<string>>
     *
     * @psalm-return list{
     *     0?: array{name: 'resend_confirmation', key: string},
     *     1?: array{name: 'resend_confirmation_target', key: string}
     * }
     */
    private function resolveResendConfirmationLimiters(
        Request $request,
        string $path,
        string $method
    ): array {
        $targetUserId = $this->resolveResendConfirmationTargetUserId($path, $method);
        if ($targetUserId === null) {
            return [];
        }

        return [
            ['name' => 'resend_confirmation', 'key' => $this->buildIpKey($request)],
            ['name' => 'resend_confirmation_target', 'key' => $this->buildUserKey($targetUserId)],
        ];
    }

    /**
     * @return array<string>|null
     *
     * @psalm-return array{name: 'registration', key: string}|null
     */
    private function resolveRegistrationLimiter(
        Request $request,
        string $path,
        string $method
    ): ?array {
        if (
            $method === 'POST'
            && preg_match('#^/api/users(?:\.[^/]+)?$#', $path) === 1
        ) {
            return ['name' => 'registration', 'key' => $this->buildIpKey($request)];
        }

        return null;
    }

    /**
     * @return array<string>|null
     *
     * @psalm-return array{name: 'oauth_token'|'refresh_token', key: string}|null
     */
    private function resolveTokenExchangeLimiter(
        Request $request,
        string $path,
        string $method
    ): ?array {
        if ($method !== 'POST') {
            return null;
        }

        if ($path === '/api/oauth/token') {
            return [
                'name' => 'oauth_token',
                'key' => $this->buildClientKey(
                    $this->clientIdentityResolver->resolveClientId($request)
                ),
            ];
        }

        if ($path === '/api/token') {
            return [
                'name' => 'refresh_token',
                'key' => $this->buildIpKey($request),
            ];
        }

        return null;
    }

    /**
     * @return array<string>|null
     *
     * @psalm-return array{name: string, key: string}|null
     */
    private function resolveExactPathIpLimiter(
        Request $request,
        string $path,
        string $method,
        string $expectedMethod,
        string $expectedPath,
        string $name
    ): ?array {
        if ($method !== $expectedMethod || $path !== $expectedPath) {
            return null;
        }

        return ['name' => $name, 'key' => $this->buildIpKey($request)];
    }

    /**
     * @return array<string>|null
     *
     * @psalm-return array{name: 'user_collection', key: string}|null
     */
    private function resolveUserCollectionLimiter(
        Request $request,
        string $path,
        string $method
    ): ?array {
        if (
            $method === 'GET'
            && preg_match('#^/api/users(?:\.[^/]+)?$#', $path) === 1
        ) {
            return ['name' => 'user_collection', 'key' => $this->buildIpKey($request)];
        }

        return null;
    }

    /**
     * @return array<array<string>>
     *
     * @psalm-return list{0?: array{name: 'recovery_codes'|'signout'|'signout_all'|'social_link_start', key: string}}
     */
    private function resolveAuthenticatedSecurityLimiters(
        Request $request,
        string $path,
        string $method
    ): array {
        if ($method !== 'POST') {
            return [];
        }

        $limiter = match (true) {
            $path === self::RECOVERY_CODES_PATH => 'recovery_codes',
            $path === self::SIGNOUT_PATH => 'signout',
            $path === self::SIGNOUT_ALL_PATH => 'signout_all',
            preg_match(self::SOCIAL_LINK_START_PATTERN, $path) === 1 => 'social_link_start',
            default => null,
        };
        if (!is_string($limiter) || $limiter === '') {
            return [];
        }

        $subject = $this->clientIdentityResolver->resolveUserSubject($request);
        if ($subject === null) {
            return [];
        }

        return [['name' => $limiter, 'key' => $this->buildUserKey($subject)]];
    }

    /**
     * @return array<string>|null
     *
     * @psalm-return array{name: 'oauth_social_callback'|'oauth_social_initiate', key: string}|null
     */
    private function resolveOAuthSocialLimiter(
        Request $request,
        string $path,
        string $method
    ): ?array {
        if ($method !== 'GET') {
            return null;
        }

        if (preg_match(self::OAUTH_SOCIAL_CALLBACK_PATTERN, $path) === 1) {
            return [
                'name' => 'oauth_social_callback',
                'key' => $this->buildIpKey($request),
            ];
        }

        if (preg_match(self::OAUTH_SOCIAL_INITIATE_PATTERN, $path) === 1) {
            return [
                'name' => 'oauth_social_initiate',
                'key' => $this->buildIpKey($request),
            ];
        }

        return null;
    }

    private function resolveUserIdFromItemRoute(string $path): ?string
    {
        if (preg_match('#^/api/users/([^/.]+)(?:\.[^/]+)?$#', $path, $matches) !== 1) {
            return null;
        }

        $id = $matches[1];
        if (in_array($id, ['batch', 'confirm'], true)) {
            return null;
        }

        return $id;
    }

    private function resolveResendConfirmationTargetUserId(
        string $path,
        string $method
    ): ?string {
        if ($method !== 'POST') {
            return null;
        }

        if (
            preg_match(
                '#^/api/users/([^/]+)/resend-confirmation-email$#',
                $path,
                $matches
            ) !== 1
        ) {
            return null;
        }

        return $matches[1];
    }

    private function buildIpKey(Request $request): string
    {
        $ipAddress = $request->getClientIp() ?? '0.0.0.0';
        return sprintf('ip:%s', $ipAddress);
    }

    private function buildUserKey(string $userId): string
    {
        return sprintf('user:%s', $userId);
    }

    private function buildClientKey(string $clientId): string
    {
        return sprintf('client:%s', $clientId);
    }
}
