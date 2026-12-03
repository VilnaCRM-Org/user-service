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
 * Security: CWE-799 - GraphQL endpoint bypasses per-endpoint rate limiters (#315, #550, #553).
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
    public const MUTATION_CONFIRM_USER = 'confirmUser';
    public const MUTATION_REQUEST_PASSWORD_RESET = 'requestPasswordResetUser';
    public const MUTATION_RESEND_EMAIL_TO_USER = 'resendEmailToUser';
    public const MUTATION_DELETE_USER = 'deleteUser';
    public const MUTATION_SETUP_TWO_FACTOR = 'setupTwoFactorUser';
    public const MUTATION_CONFIRM_TWO_FACTOR = 'confirmTwoFactorUser';
    public const MUTATION_DISABLE_TWO_FACTOR = 'disableTwoFactorUser';
    public const MUTATION_REGENERATE_RECOVERY_CODES = 'regenerateRecoveryCodesUser';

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
        self::MUTATION_CONFIRM_USER,
        self::MUTATION_REQUEST_PASSWORD_RESET,
        self::MUTATION_RESEND_EMAIL_TO_USER,
        self::MUTATION_DELETE_USER,
        self::MUTATION_SETUP_TWO_FACTOR,
        self::MUTATION_CONFIRM_TWO_FACTOR,
        self::MUTATION_DISABLE_TWO_FACTOR,
        self::MUTATION_REGENERATE_RECOVERY_CODES,
    ];

    /**
     * The limiter of each mutation that is throttled per client IP, using the same
     * limiter names as the REST counterparts.
     */
    private const IP_LIMITERS = [
        self::MUTATION_PASSKEY_SIGN_IN_COMPLETE => 'signin_ip',
        self::MUTATION_REFRESH_TOKEN => 'refresh_token',
        self::MUTATION_COMPLETE_TWO_FACTOR => 'twofa_verification_ip',
        self::MUTATION_CONFIRM_PASSWORD_RESET => 'password_reset_confirm',
        self::MUTATION_CONFIRM_EMAIL_CHANGE => 'email_confirmation',
        self::MUTATION_CANCEL_EMAIL_CHANGE => 'email_confirmation',
        self::MUTATION_CONFIRM_USER => 'email_confirmation',
        self::MUTATION_REQUEST_PASSWORD_RESET => 'password_reset_ip',
        self::MUTATION_CREATE_USER => 'registration',
        self::MUTATION_PASSKEY_SIGN_UP_OPTIONS => 'registration',
        self::MUTATION_PASSKEY_SIGN_UP_COMPLETE => 'registration',
        self::MUTATION_PASSKEY_REGISTRATION_OPTIONS => 'registration',
        self::MUTATION_PASSKEY_REGISTRATION_COMPLETE => 'registration',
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
        self::MUTATION_DELETE_USER => 'user_delete',
        self::MUTATION_SETUP_TWO_FACTOR => 'twofa_setup',
        self::MUTATION_CONFIRM_TWO_FACTOR => 'twofa_confirm',
        self::MUTATION_DISABLE_TWO_FACTOR => 'twofa_disable',
        self::MUTATION_REGENERATE_RECOVERY_CODES => 'recovery_codes',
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
            self::MUTATION_RESEND_EMAIL_TO_USER => $this->resolveResendTargets(
                $request,
                $input
            ),
            default => $this->resolveAccountTargets($request, $mutation),
        };
    }

    /**
     * @return list<array{name: string, key: string}>
     */
    private function resolveAccountTargets(Request $request, string $mutation): array
    {
        $ipLimiter = self::IP_LIMITERS[$mutation] ?? null;
        if ($ipLimiter !== null) {
            return $this->ipTarget($request, $ipLimiter);
        }

        $limiter = self::USER_LIMITERS[$mutation] ?? null;

        return $limiter === null ? [] : $this->resolveAuthenticatedTargets($request, $limiter);
    }

    /**
     * Mirrors POST /api/users/{id}/resend-confirmation-email: always the IP limiter, plus the
     * per-target limiter when the input names the user (IRI or bare id). The id is
     * percent-decoded like the REST path, and a query string or fragment is dropped, so that
     * neither can spread one user over several limiter keys.
     *
     * @param array<array-key, array|bool|float|int|string|null> $input
     *
     * @return list<array{name: string, key: string}>
     */
    private function resolveResendTargets(Request $request, array $input): array
    {
        $targets = $this->ipTarget($request, 'resend_confirmation');

        $id = rawurldecode($this->resolveInputString($input, 'id') ?? '');
        $segments = explode('/', substr($id, 0, strcspn($id, '?#')));
        $targetId = end($segments);
        if ($targetId !== '') {
            $targets[] = [
                'name' => 'resend_confirmation_target',
                'key' => $this->buildUserKey($targetId),
            ];
        }

        return $targets;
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
