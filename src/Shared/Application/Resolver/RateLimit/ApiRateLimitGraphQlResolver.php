<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\DTO\GraphQlMutationInvocation;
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
    public const MUTATION_UNLINK_SOCIAL_IDENTITY = 'unlinkSocialIdentityUser';
    public const MUTATION_CREATE_USER = 'createUser';
    public const MUTATION_PASSKEY_SIGN_UP_OPTIONS = 'passkeySignUpOptionsUser';
    public const MUTATION_PASSKEY_SIGN_UP_COMPLETE = 'passkeySignUpCompleteUser';
    public const MUTATION_PASSKEY_SIGN_IN_OPTIONS = 'passkeySignInOptionsUser';
    public const MUTATION_PASSKEY_SIGN_IN_COMPLETE = 'passkeySignInCompleteUser';
    public const MUTATION_PASSKEY_REGISTRATION_OPTIONS = 'passkeyRegistrationOptionsUser';
    public const MUTATION_PASSKEY_REGISTRATION_COMPLETE = 'passkeyRegistrationCompleteUser';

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
        self::MUTATION_UNLINK_SOCIAL_IDENTITY,
        self::MUTATION_CREATE_USER,
        self::MUTATION_PASSKEY_SIGN_UP_OPTIONS,
        self::MUTATION_PASSKEY_SIGN_UP_COMPLETE,
        self::MUTATION_PASSKEY_SIGN_IN_OPTIONS,
        self::MUTATION_PASSKEY_SIGN_IN_COMPLETE,
        self::MUTATION_PASSKEY_REGISTRATION_OPTIONS,
        self::MUTATION_PASSKEY_REGISTRATION_COMPLETE,
    ];

    /**
     * Mutations that create an account or a passkey, throttled per IP like the
     * REST registration endpoints.
     */
    private const REGISTRATION_MUTATIONS = [
        self::MUTATION_CREATE_USER,
        self::MUTATION_PASSKEY_SIGN_UP_OPTIONS,
        self::MUTATION_PASSKEY_SIGN_UP_COMPLETE,
        self::MUTATION_PASSKEY_REGISTRATION_OPTIONS,
        self::MUTATION_PASSKEY_REGISTRATION_COMPLETE,
    ];

    /**
     * The limiter of each mutation that is throttled per signed-in user.
     */
    private const USER_LIMITERS = [
        self::MUTATION_UPDATE_USER => 'user_update',
        self::MUTATION_SET_PASSWORD => 'user_update',
        self::MUTATION_SIGN_OUT => 'signout',
        self::MUTATION_SIGN_OUT_ALL => 'signout_all',
        self::MUTATION_REMOVE_AVATAR => 'user_avatar',
        self::MUTATION_UNLINK_SOCIAL_IDENTITY => 'social_unlink',
    ];

    private const GRAPHQL_PATH = '/api/graphql';

    public function __construct(
        private GraphQlMutationInvocationExtractor $mutationExtractor,
        private ApiRateLimitClientIdentityResolver $clientIdentityResolver,
        private ApiRateLimitPathResolver $pathResolver,
        private PendingTwoFactorUserResolver $twoFactorUserResolver,
    ) {
    }

    /**
     * Phase 1: every target that needs no repository read. Each completeTwoFactorUser
     * occurrence yields one twofa_verification_ip target, so consuming these first caps
     * the pending-session reads that resolveDeferred() may do for the request.
     *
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
        $targets = [];
        foreach ($this->mutationExtractor->extract($request) as $invocation) {
            $fieldTargets = $this->resolveMutationTargets(
                $request,
                $invocation->field,
                $invocation->input
            );
            foreach ($fieldTargets as $target) {
                $targets[] = $target;
            }
        }

        return $targets;
    }

    /**
     * Phase 2: the per-user completeTwoFactorUser targets. It reads pending sessions, so
     * the caller must run it only after every target of resolve() has been consumed.
     *
     * @return list<array{name: string, key: string}>
     */
    public function resolveDeferred(Request $request): array
    {
        if ($this->pathResolver->resolve($request) !== self::GRAPHQL_PATH) {
            return [];
        }

        $invocations = $this->mutationExtractor->extract($request);
        $sessionIds = $this->collectPendingSessionIds($invocations);
        $userIdsBySession = $this->twoFactorUserResolver->resolve($sessionIds);

        $targets = [];
        foreach ($sessionIds as $sessionId) {
            if (isset($userIdsBySession[$sessionId])) {
                $targets[] = [
                    'name' => 'twofa_verification_user',
                    'key' => $this->buildUserKey($userIdsBySession[$sessionId]),
                ];
            }
        }

        return $targets;
    }

    /**
     * @param list<GraphQlMutationInvocation> $invocations
     *
     * @return list<string>
     */
    private function collectPendingSessionIds(array $invocations): array
    {
        $sessionIds = [];
        foreach ($invocations as $invocation) {
            $sessionId = $this->resolveInputString($invocation->input, 'pendingSessionId');
            if ($invocation->field === self::MUTATION_COMPLETE_TWO_FACTOR && $sessionId !== null) {
                $sessionIds[] = $sessionId;
            }
        }

        return $sessionIds;
    }

    /**
     * @param array<array-key, array|bool|float|int|string|null> $input
     *
     * @return list<array{name: string, key: string}>
     */
    private function resolveMutationTargets(
        Request $request,
        string $mutation,
        array $input
    ): array {
        return match ($mutation) {
            self::MUTATION_SIGN_IN,
            self::MUTATION_PASSKEY_SIGN_IN_OPTIONS => $this->resolveSignInTargets(
                $request,
                $input
            ),
            self::MUTATION_PASSKEY_SIGN_IN_COMPLETE => $this->ipTarget($request, 'signin_ip'),
            self::MUTATION_REFRESH_TOKEN => $this->ipTarget($request, 'refresh_token'),
            self::MUTATION_COMPLETE_TWO_FACTOR => $this->ipTarget(
                $request,
                'twofa_verification_ip'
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
        if (in_array($mutation, self::REGISTRATION_MUTATIONS, true)) {
            return $this->ipTarget($request, 'registration');
        }

        if (
            $mutation === self::MUTATION_CONFIRM_EMAIL_CHANGE
            || $mutation === self::MUTATION_CANCEL_EMAIL_CHANGE
        ) {
            return $this->ipTarget($request, 'email_confirmation');
        }

        $limiter = self::USER_LIMITERS[$mutation] ?? null;

        return $limiter === null ? [] : $this->resolveAuthenticatedTargets($request, $limiter);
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

        $email = strtolower(trim($this->resolveInputString($input, 'email') ?? ''));
        if ($email !== '') {
            $targets[] = ['name' => 'signin_email', 'key' => $this->buildEmailKey($email)];
        }

        return $targets;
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
