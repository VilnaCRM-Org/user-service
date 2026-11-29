<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\ApiRateLimitRequestResolver;
use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitRequestResolverEncodedPathTest extends RateLimitClientTestCase
{
    private const CLIENT_IP = '203.0.113.9';

    private ApiRateLimitRequestResolver $resolver;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->resolver = $this->createRequestResolver();
    }

    public function testSupportsEncodedApiPrefix(): void
    {
        self::assertTrue($this->resolver->supports(Request::create('/%61pi/users')));
    }

    public function testSupportsStillRejectsNonApiEncodedPath(): void
    {
        self::assertFalse($this->resolver->supports(Request::create('/%68ealthz')));
    }

    public function testEncodedRegistrationPathResolvesLikeDecodedPath(): void
    {
        self::assertSame(
            $this->limiterNames('/api/users', 'POST'),
            $this->limiterNames('/%61pi/users', 'POST')
        );
        self::assertContains('registration', $this->limiterNames('/%61pi/users', 'POST'));
    }

    public function testEncodedPasswordResetPathResolvesLikeDecodedPath(): void
    {
        self::assertSame(
            ['password_reset_ip'],
            $this->limiterNames('/api/reset%2Dpassword', 'POST')
        );
    }

    public function testEncodedPasswordResetConfirmPathResolvesLikeDecodedPath(): void
    {
        self::assertSame(
            ['password_reset_confirm'],
            $this->limiterNames('/api/reset-password/c%6Fnfirm', 'POST')
        );
    }

    public function testEncodedTokenPathsResolveLikeDecodedPaths(): void
    {
        self::assertSame(['refresh_token'], $this->limiterNames('/api/t%6Fken', 'POST'));
        self::assertSame(['oauth_token'], $this->limiterNames('/api/oauth/t%6Fken', 'POST'));
    }

    public function testEncodedEmailConfirmationPathResolvesLikeDecodedPath(): void
    {
        self::assertSame(
            ['email_confirmation'],
            $this->limiterNames('/api/users/c%6Fnfirm', 'PATCH')
        );
    }

    public function testEncodedUserCollectionPathResolvesLikeDecodedPath(): void
    {
        self::assertSame(
            $this->limiterNames('/api/users', 'GET'),
            $this->limiterNames('/api/us%65rs', 'GET')
        );
    }

    public function testEncodedUserItemPathResolvesLikeDecodedPath(): void
    {
        $id = $this->faker->uuid();

        self::assertSame(
            [['name' => 'user_update', 'key' => 'user:' . $id]],
            $this->resolver->resolveEndpointLimiters($this->createRequest(
                '/api/%75sers/' . $id,
                'PATCH'
            ))
        );
    }

    public function testEncodedResendConfirmationPathResolvesLikeDecodedPath(): void
    {
        $id = $this->faker->uuid();

        self::assertSame(
            ['resend_confirmation', 'resend_confirmation_target'],
            $this->limiterNames('/api/users/' . $id . '/resend-confirm%61tion-email', 'POST')
        );
    }

    public function testEncodedOAuthSocialPathsResolveLikeDecodedPaths(): void
    {
        self::assertSame(
            ['oauth_social_initiate'],
            $this->limiterNames('/api/auth/s%6Fcial/github', 'GET')
        );
        self::assertSame(
            ['oauth_social_callback'],
            $this->limiterNames('/api/auth/social/github/c%61llback', 'GET')
        );
    }

    public function testEncodedSignInPathResolvesViaAuthTargetResolver(): void
    {
        self::assertSame(['signin_ip'], $this->limiterNames('/api/sign%69n', 'POST'));
    }

    public function testEncodedGraphQlPathResolvesViaGraphQlResolver(): void
    {
        $request = $this->createRequest('/api/graphq%6C', 'POST', json_encode([
            'query' => 'mutation { refreshToken(input: {}) { clientMutationId } }',
        ], JSON_THROW_ON_ERROR));

        self::assertSame(
            [['name' => 'refresh_token', 'key' => 'ip:' . self::CLIENT_IP]],
            $this->resolver->resolveEndpointLimiters($request)
        );
    }

    /**
     * @return list<string>
     */
    private function limiterNames(string $path, string $method): array
    {
        $targets = $this->resolver->resolveEndpointLimiters(
            $this->createRequest($path, $method)
        );

        return array_column($targets, 'name');
    }

    private function createRequest(string $path, string $method, ?string $body = null): Request
    {
        return Request::create(
            $path,
            $method,
            [],
            [],
            [],
            ['REMOTE_ADDR' => self::CLIENT_IP, 'CONTENT_TYPE' => 'application/json'],
            $body
        );
    }
}
