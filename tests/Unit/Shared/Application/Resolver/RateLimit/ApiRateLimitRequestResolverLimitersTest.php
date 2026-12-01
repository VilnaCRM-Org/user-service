<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Converter\JwtTokenConverterInterface;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitRequestResolver;
use App\User\Domain\Entity\PendingTwoFactor;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use DateTimeImmutable;
use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitRequestResolverLimitersTest extends ApiRateLimitRequestResolverTestCase
{
    private ApiRateLimitRequestResolver $resolver;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->resolver = $this->createRequestResolver();
    }

    public function testResolveGlobalLimiterReturnsAnonymousWhenNoAuth(): void
    {
        $clientIp = $this->faker->ipv4();
        $request = Request::create('/api/users', 'GET', [], [], [], ['REMOTE_ADDR' => $clientIp]);

        $result = $this->resolver->resolveGlobalLimiter($request);

        self::assertSame('global_api_anonymous', $result['name']);
        self::assertSame('ip:' . $clientIp, $result['key']);
    }

    public function testResolveGlobalLimiterReturnsAuthenticatedForValidJwt(): void
    {
        $now = time();
        $jwtConverter = $this->createMock(JwtTokenConverterInterface::class);
        $jwtConverter->method('decode')->willReturn([
            'iss' => 'vilnacrm-user-service',
            'aud' => 'vilnacrm-api',
            'sub' => $this->faker->uuid(),
            'nbf' => $now - 10,
            'exp' => $now + 900,
        ]);

        $clientIp = $this->faker->ipv4();
        $resolver = $this->createRequestResolver($jwtConverter);
        $request = Request::create('/api/users', 'GET', [], [], [], ['REMOTE_ADDR' => $clientIp]);
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        $result = $resolver->resolveGlobalLimiter($request);

        self::assertSame('global_api_authenticated', $result['name']);
        self::assertSame('ip:' . $clientIp, $result['key']);
    }

    public function testResolveEndpointLimitersForRegistrationPost(): void
    {
        $clientIp = $this->faker->ipv4();
        $request = Request::create('/api/users', 'POST', [], [], [], ['REMOTE_ADDR' => $clientIp]);

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertArrayHasKey('registration', $byName);
        self::assertSame('ip:' . $clientIp, $byName['registration']);
    }

    /**
     * @dataProvider passkeyRegistrationLimiterPathProvider
     */
    public function testResolveEndpointLimitersForPasskeyRegistrationPath(string $path): void
    {
        $clientIp = $this->faker->ipv4();
        $request = Request::create(
            $path,
            'POST',
            [],
            [],
            [],
            ['REMOTE_ADDR' => $clientIp]
        );

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertArrayHasKey('registration', $byName);
        self::assertSame('ip:' . $clientIp, $byName['registration']);
    }

    /**
     * @psalm-return \Generator<string, list{string}, void, void>
     */
    public static function passkeyRegistrationLimiterPathProvider(): \Generator
    {
        yield 'signup options' => ['/api/passkeys/signup/options'];
        yield 'signup complete' => ['/api/passkeys/signup/complete'];
        yield 'authenticated registration options' => ['/api/passkeys/register/options'];
        yield 'authenticated registration complete' => ['/api/passkeys/register/complete'];
    }

    public function testResolveEndpointLimitersForUserCollectionGet(): void
    {
        $clientIp = $this->faker->ipv4();
        $request = Request::create('/api/users', 'GET', [], [], [], ['REMOTE_ADDR' => $clientIp]);

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertArrayHasKey('user_collection', $byName);
        self::assertSame('ip:' . $clientIp, $byName['user_collection']);
    }

    public function testResolveEndpointLimitersForOauthTokenPath(): void
    {
        $request = Request::create('/api/token', 'POST', [], [], [], [
            'REMOTE_ADDR' => '127.0.0.1',
        ]);

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertArrayHasKey('refresh_token', $byName);
        self::assertSame('ip:127.0.0.1', $byName['refresh_token']);
    }

    public function testResolveEndpointLimitersForOauthAlternatePath(): void
    {
        $request = Request::create(
            '/api/oauth/token',
            'POST',
            [],
            [],
            [],
            ['REMOTE_ADDR' => '127.0.0.1']
        );

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $names = array_column($limiters, 'name');

        self::assertContains('oauth_token', $names);
    }

    public function testResolveEndpointLimitersOauthTokenUsesClientIdFromBasicAuth(): void
    {
        $clientId = $this->faker->lexify('client???');
        $request = Request::create('/api/token', 'POST', [], [], [], [
            'REMOTE_ADDR' => '127.0.0.1',
        ]);
        $request->headers->set('Authorization', 'Basic ' . base64_encode($clientId . ':secret'));

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertSame('ip:127.0.0.1', $byName['refresh_token']);
    }

    public function testResolveEndpointLimitersOauthAlternatePathUsesClientIdFromBasicAuth(): void
    {
        $clientId = $this->faker->lexify('client???');
        $request = Request::create(
            '/api/oauth/token',
            'POST',
            [],
            [],
            [],
            ['REMOTE_ADDR' => '127.0.0.1']
        );
        $request->headers->set('Authorization', 'Basic ' . base64_encode($clientId . ':secret'));

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertSame('client:' . $clientId, $byName['oauth_token']);
    }

    public function testResolveEndpointLimitersForEmailConfirmation(): void
    {
        $clientIp = $this->faker->ipv4();
        $request = Request::create(
            '/api/users/confirm',
            'PATCH',
            [],
            [],
            [],
            ['REMOTE_ADDR' => $clientIp]
        );

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertArrayHasKey('email_confirmation', $byName);
        self::assertSame('ip:' . $clientIp, $byName['email_confirmation']);
    }

    public function testResolveEndpointLimitersForPasswordResetRequest(): void
    {
        $clientIp = $this->faker->ipv4();
        $request = Request::create(
            '/api/reset-password',
            'POST',
            [],
            [],
            [],
            ['REMOTE_ADDR' => $clientIp]
        );

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertArrayHasKey('password_reset_ip', $byName);
        self::assertSame('ip:' . $clientIp, $byName['password_reset_ip']);
    }

    public function testResolveEndpointLimitersSkipsPasswordResetIpForConfirmPath(): void
    {
        $request = Request::create('/api/reset-password/confirm', 'POST', [], [], [], [
            'REMOTE_ADDR' => '127.0.0.1',
        ]);

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $names = array_column($limiters, 'name');

        self::assertNotContains('password_reset_ip', $names);
        self::assertContains('password_reset_confirm', $names);
    }

    public function testResolveEndpointLimitersSkipsPasswordResetIpForGetMethod(): void
    {
        $request = Request::create('/api/reset-password', 'GET');

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $names = array_column($limiters, 'name');

        self::assertNotContains('password_reset_ip', $names);
    }

    public function testResolveEndpointLimitersForSignIn(): void
    {
        $clientIp = $this->faker->ipv4();
        $request = Request::create('/api/signin', 'POST', [], [], [], ['REMOTE_ADDR' => $clientIp]);

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertArrayHasKey('signin_ip', $byName);
        self::assertSame('ip:' . $clientIp, $byName['signin_ip']);
    }

    public function testResolveEndpointLimitersForSignInWithEmailInBody(): void
    {
        $email = $this->faker->email();
        $request = Request::create(
            '/api/signin',
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/json'],
            json_encode(['email' => $email], JSON_THROW_ON_ERROR)
        );

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $byName = array_column($limiters, 'key', 'name');

        self::assertArrayHasKey('signin_email', $byName);
        self::assertSame('email:' . strtolower(trim($email)), $byName['signin_email']);
    }

    public function testResolveEndpointLimitersForSignInTwoFactor(): void
    {
        $request = Request::create('/api/signin/2fa', 'POST');

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $names = array_column($limiters, 'name');

        self::assertContains('twofa_verification_ip', $names);
    }

    public function testResolveEndpointLimitersReturnsEmptyForUnrecognizedApiPath(): void
    {
        $request = Request::create('/api/health', 'GET');

        $limiters = $this->resolver->resolveEndpointLimiters($request);

        self::assertSame([], $limiters);
    }

    public function testResolveEndpointLimitersForRegistrationWithFormatExtension(): void
    {
        $request = Request::create('/api/users.json', 'POST');

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $names = array_column($limiters, 'name');

        self::assertContains('registration', $names);
    }

    public function testResolveEndpointLimitersForCollectionWithFormatExtension(): void
    {
        $request = Request::create('/api/users.jsonld', 'GET');

        $limiters = $this->resolver->resolveEndpointLimiters($request);
        $names = array_column($limiters, 'name');

        self::assertContains('user_collection', $names);
    }

    public function testResolveEndpointLimitersForGraphQlSignInMutation(): void
    {
        $email = $this->faker->email();
        $request = Request::create(
            '/api/graphql',
            'POST',
            [],
            [],
            [],
            ['REMOTE_ADDR' => '203.0.113.11', 'CONTENT_TYPE' => 'application/json'],
            json_encode([
                'query' => 'mutation { signInUser(input: $input) { id } }',
                'variables' => ['input' => ['email' => $email, 'password' => 'secret']],
            ], JSON_THROW_ON_ERROR)
        );

        $byName = array_column(
            $this->resolver->resolveEndpointLimiters($request),
            'key',
            'name'
        );

        self::assertSame('ip:203.0.113.11', $byName['signin_ip']);
        self::assertSame('email:' . strtolower(trim($email)), $byName['signin_email']);
    }

    public function testResolveEndpointLimitersForGraphQlRefreshTokenMutation(): void
    {
        $request = Request::create(
            '/api/graphql',
            'POST',
            [],
            [],
            [],
            ['REMOTE_ADDR' => '203.0.113.12', 'CONTENT_TYPE' => 'application/json'],
            json_encode([
                'query' => 'mutation { refreshTokenUser(input: {refreshToken: "x"}) { id } }',
            ], JSON_THROW_ON_ERROR)
        );

        $byName = array_column(
            $this->resolver->resolveEndpointLimiters($request),
            'key',
            'name'
        );

        self::assertSame('ip:203.0.113.12', $byName['refresh_token']);
    }

    public function testCompleteTwoFactorUserMutationConsumesEachLimiterExactlyOnce(): void
    {
        [$sessionId, $userId] = [$this->faker->uuid(), $this->faker->uuid()];
        $repository = $this->createMock(PendingTwoFactorRepositoryInterface::class);
        $repository->method('findById')->willReturn(
            new PendingTwoFactor($sessionId, $userId, new DateTimeImmutable())
        );
        $request = $this->createGraphQlMutationRequest(
            'mutation($i: completeTwoFactorUserInput!) { completeTwoFactorUser(input: $i) { id } }',
            ['i' => ['pendingSessionId' => $sessionId]],
            '203.0.113.13'
        );

        $resolver = $this->createRequestResolver(null, $repository);

        self::assertSame(
            [['name' => 'twofa_verification_ip', 'key' => 'ip:203.0.113.13']],
            $resolver->resolveEndpointLimiters($request)
        );
        self::assertSame(
            [['name' => 'twofa_verification_user', 'key' => 'user:' . $userId]],
            $resolver->resolveDeferredEndpointLimiters($request)
        );
    }
}
