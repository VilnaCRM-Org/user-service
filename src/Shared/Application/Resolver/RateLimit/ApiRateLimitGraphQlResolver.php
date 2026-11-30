<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use Symfony\Component\HttpFoundation\Request;

/**
 * Maps sensitive GraphQL mutations to the same rate-limiter targets that protect
 * their REST counterparts so that POST /api/graphql cannot be used to bypass the
 * per-endpoint sign-in, refresh, 2FA and password-reset throttles.
 *
 * Security: CWE-799 - GraphQL endpoint bypasses per-endpoint rate limiters (#315, #550).
 */
final readonly class ApiRateLimitGraphQlResolver
{
    public const MUTATION_SIGN_IN = 'signInUser';
    public const MUTATION_REFRESH_TOKEN = 'refreshTokenUser';
    public const MUTATION_COMPLETE_TWO_FACTOR = 'completeTwoFactorUser';
    public const MUTATION_CONFIRM_PASSWORD_RESET = 'confirmPasswordResetUser';
    public const MUTATION_SIGN_OUT = 'signOutUser';
    public const MUTATION_SIGN_OUT_ALL = 'signOutAllUser';
    public const MUTATION_UPDATE_USER = 'updateUser';
    public const MUTATION_SET_PASSWORD = 'setPasswordUser';
    public const MUTATION_CONFIRM_EMAIL_CHANGE = 'confirmEmailChangeUser';
    public const MUTATION_CANCEL_EMAIL_CHANGE = 'cancelEmailChangeUser';
    public const MUTATION_REMOVE_AVATAR = 'removeAvatarUser';

    /**
     * Every GraphQL mutation field this resolver throttles. Must stay equal to the
     * field names in .github/graphql-spec/spec; a unit test enforces it.
     */
    public const THROTTLED_MUTATIONS = [
        self::MUTATION_SIGN_IN,
        self::MUTATION_REFRESH_TOKEN,
        self::MUTATION_COMPLETE_TWO_FACTOR,
        self::MUTATION_CONFIRM_PASSWORD_RESET,
        self::MUTATION_SIGN_OUT,
        self::MUTATION_SIGN_OUT_ALL,
        self::MUTATION_UPDATE_USER,
        self::MUTATION_SET_PASSWORD,
        self::MUTATION_CONFIRM_EMAIL_CHANGE,
        self::MUTATION_CANCEL_EMAIL_CHANGE,
        self::MUTATION_REMOVE_AVATAR,
    ];

    private const GRAPHQL_PATH = '/api/graphql';

    /**
     * Distinct pending 2FA sessions read per request. Equals the per-IP budget of
     * `twofa_verification_ip` (TWOFA_VERIFICATION_IP_RATE_LIMIT_MAX_REQUESTS=5): a
     * request carrying more completeTwoFactorUser fields than that is rejected by the
     * IP limiter anyway, so further sessions only get the IP target and cost no read.
     */
    private const MAX_PENDING_SESSION_LOOKUPS = 5;

    public function __construct(
        private GraphQlMutationInvocationExtractor $mutationExtractor,
        private ApiRateLimitClientIdentityResolver $clientIdentityResolver,
        private ApiRateLimitPathResolver $pathResolver,
        private ?PendingTwoFactorRepositoryInterface $pendingTwoFactorRepository = null,
    ) {
    }

    /**
     * @return list<array{name: string, key: string}>
     */
    public function resolve(Request $request): array
    {
        if ($this->pathResolver->resolve($request) !== self::GRAPHQL_PATH) {
            return [];
        }

        // One entry per field occurrence: every aliased or repeated mutation
        // executes server-side, so each consumes its own limiter token with its
        // own input (e.g. two signInUser calls for different emails).
        // Pending 2FA sessions are looked up once per request, however many aliases
        // reference them, and at most MAX_PENDING_SESSION_LOOKUPS distinct sessions are read.
        $targets = [];
        $userIdsBySession = [];
        foreach ($this->mutationExtractor->extract($request) as $invocation) {
            $fieldTargets = $this->resolveMutationTargets(
                $request,
                $invocation->field,
                $invocation->input,
                $userIdsBySession
            );
            foreach ($fieldTargets as $target) {
                $targets[] = $target;
            }
        }

        return $targets;
    }

    /**
     * @param array<array-key, array|bool|float|int|string|null> $input
     * @param array<string, string|null> $userIdsBySession
     *
     * @return list<array{name: string, key: string}>
     */
    private function resolveMutationTargets(
        Request $request,
        string $mutation,
        array $input,
        array &$userIdsBySession
    ): array {
        return match ($mutation) {
            self::MUTATION_SIGN_IN => $this->resolveSignInTargets($request, $input),
            self::MUTATION_REFRESH_TOKEN => $this->ipTarget($request, 'refresh_token'),
            self::MUTATION_COMPLETE_TWO_FACTOR => $this->resolveTwoFactorTargets(
                $request,
                $input,
                $userIdsBySession
            ),
            self::MUTATION_CONFIRM_PASSWORD_RESET => $this->ipTarget(
                $request,
                'password_reset_confirm'
            ),
            default => $this->resolveAccountTargets($request, $mutation),
        };
    }

    /**
     * @return list<array{name: string, key: string}>
     */
    private function resolveAccountTargets(Request $request, string $mutation): array
    {
        return match ($mutation) {
            self::MUTATION_UPDATE_USER, self::MUTATION_SET_PASSWORD => $this
                ->resolveAuthenticatedTargets($request, 'user_update'),
            self::MUTATION_CONFIRM_EMAIL_CHANGE, self::MUTATION_CANCEL_EMAIL_CHANGE => $this
                ->ipTarget($request, 'email_confirmation'),
            self::MUTATION_SIGN_OUT => $this->resolveAuthenticatedTargets($request, 'signout'),
            self::MUTATION_SIGN_OUT_ALL => $this->resolveAuthenticatedTargets(
                $request,
                'signout_all'
            ),
            self::MUTATION_REMOVE_AVATAR => $this->resolveAuthenticatedTargets(
                $request,
                'user_avatar'
            ),
            default => [],
        };
    }

    /**
     * @return list<array{name: string, key: string}>
     */
    private function ipTarget(Request $request, string $name): array
    {
        return [['name' => $name, 'key' => $this->buildIpKey($request)]];
    }

    /**
     * @param array<array-key, array|bool|float|int|string|null> $input
     *
     * @return list<array{name: string, key: string}>
     */
    private function resolveSignInTargets(Request $request, array $input): array
    {
        $targets = [['name' => 'signin_ip', 'key' => $this->buildIpKey($request)]];

        $email = $this->resolveInputString($input, 'email');
        if ($email !== null) {
            $targets[] = [
                'name' => 'signin_email',
                'key' => $this->buildEmailKey(strtolower(trim($email))),
            ];
        }

        return $targets;
    }

    /**
     * @param array<array-key, array|bool|float|int|string|null> $input
     * @param array<string, string|null> $userIdsBySession
     *
     * @return list<array{name: string, key: string}>
     */
    private function resolveTwoFactorTargets(
        Request $request,
        array $input,
        array &$userIdsBySession
    ): array {
        $targets = [['name' => 'twofa_verification_ip', 'key' => $this->buildIpKey($request)]];

        $userId = $this->resolveTwoFactorUserId($input, $userIdsBySession);
        if ($userId !== null) {
            $targets[] = [
                'name' => 'twofa_verification_user',
                'key' => $this->buildUserKey($userId),
            ];
        }

        return $targets;
    }

    /**
     * @param array<array-key, array|bool|float|int|string|null> $input
     * @param array<string, string|null> $userIdsBySession
     */
    private function resolveTwoFactorUserId(array $input, array &$userIdsBySession): ?string
    {
        $pendingSessionId = $this->resolveInputString($input, 'pendingSessionId');
        if ($pendingSessionId === null || $this->pendingTwoFactorRepository === null) {
            return null;
        }

        if (array_key_exists($pendingSessionId, $userIdsBySession)) {
            return $userIdsBySession[$pendingSessionId];
        }

        if (count($userIdsBySession) >= self::MAX_PENDING_SESSION_LOOKUPS) {
            return null;
        }

        $userId = $this->pendingTwoFactorRepository->findById($pendingSessionId)?->getUserId();
        $userIdsBySession[$pendingSessionId] = is_string($userId) && $userId !== ''
            ? $userId
            : null;

        return $userIdsBySession[$pendingSessionId];
    }

    /**
     * @return list<array{name: string, key: string}>
     */
    private function resolveAuthenticatedTargets(Request $request, string $limiterName): array
    {
        $subject = $this->clientIdentityResolver->resolveUserSubject($request);
        if ($subject === null) {
            return [];
        }

        return [['name' => $limiterName, 'key' => $this->buildUserKey($subject)]];
    }

    /**
     * @param array<array-key, array|bool|float|int|string|null> $input
     */
    private function resolveInputString(array $input, string $key): ?string
    {
        $value = $input[$key] ?? null;

        return is_string($value) && $value !== '' ? $value : null;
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

    private function buildEmailKey(string $email): string
    {
        return sprintf('email:%s', $email);
    }
}
