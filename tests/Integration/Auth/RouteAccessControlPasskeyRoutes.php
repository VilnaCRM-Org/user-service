<?php

declare(strict_types=1);

namespace App\Tests\Integration\Auth;

final class RouteAccessControlPasskeyRoutes
{
    /**
     * @psalm-return \Generator<string, list{string, 'POST', string}, void, void>
     */
    public static function publicRoutes(): \Generator
    {
        yield 'POST /api/passkeys/signup/options' => [
            '/api/passkeys/signup/options',
            'POST',
            self::passkeySignupOptionsJson(),
        ];
        yield 'POST /api/passkeys/signup/complete' => [
            '/api/passkeys/signup/complete',
            'POST',
            self::invalidPasskeyCompleteJson(),
        ];
        yield 'POST /api/passkeys/signin/options' => [
            '/api/passkeys/signin/options',
            'POST',
            self::passkeySignInOptionsJson(),
        ];
        yield 'POST /api/passkeys/signin/complete' => [
            '/api/passkeys/signin/complete',
            'POST',
            self::invalidPasskeyCompleteJson(),
        ];
    }

    /**
     * @psalm-return \Generator<string, list{string, string, string}, void, void>
     */
    public static function protectedRoutes(): \Generator
    {
        yield 'POST /api/passkeys/register/options' => [
            '/api/passkeys/register/options',
            'POST',
            '{}',
        ];
        yield 'POST /api/passkeys/register/complete' => [
            '/api/passkeys/register/complete',
            'POST',
            self::invalidPasskeyCompleteJson(),
        ];
    }

    private static function passkeySignupOptionsJson(): string
    {
        return self::json([
            'email' => '',
            'initials' => '',
            'displayName' => 'Route Passkey',
        ]);
    }

    private static function passkeySignInOptionsJson(): string
    {
        return self::json([
            'email' => '',
            'rememberMe' => false,
        ]);
    }

    private static function invalidPasskeyCompleteJson(): string
    {
        return self::json([
            'challengeId' => 'challenge-id',
            'credential' => [],
        ]);
    }

    /**
     * @param array<string, scalar|array|null> $payload
     */
    private static function json(array $payload): string
    {
        return json_encode($payload, JSON_THROW_ON_ERROR);
    }
}
