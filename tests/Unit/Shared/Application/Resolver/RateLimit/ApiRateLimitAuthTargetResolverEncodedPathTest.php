<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitAuthTargetResolverEncodedPathTest extends
    ApiRateLimitAuthTargetResolverTestCase
{
    public function testEncodedSignInPathMatchesDecodedPath(): void
    {
        $resolver = $this->createAuthTargetResolver();
        $server = ['REMOTE_ADDR' => '198.51.100.4'];
        $plain = Request::create('/api/signin', 'POST', [], [], [], $server);
        $encoded = Request::create('/%61pi/sign%69n', 'POST', [], [], [], $server);

        self::assertSame($resolver->resolve($plain), $resolver->resolve($encoded));
        self::assertSame('signin_ip', $resolver->resolve($encoded)[0]['name']);
    }

    public function testEncodedSignInTwoFactorPathMatchesDecodedPath(): void
    {
        $resolver = $this->createAuthTargetResolver();
        $request = Request::create('/api/signin/2f%61', 'POST', [], [], [], [
            'REMOTE_ADDR' => '198.51.100.4',
        ]);

        self::assertSame(
            'twofa_verification_ip',
            $resolver->resolve($request)[0]['name']
        );
    }

    public function testEncodedGraphQlPathAppliesTwoFactorLimiters(): void
    {
        $resolver = $this->createAuthTargetResolver();
        $request = Request::create(
            '/api/graphq%6C',
            'POST',
            [],
            [],
            [],
            ['REMOTE_ADDR' => '198.51.100.4', 'CONTENT_TYPE' => 'application/json'],
            json_encode(
                ['query' => 'mutation { completeTwoFactorUser(input: {}) { id } }'],
                JSON_THROW_ON_ERROR
            )
        );

        self::assertSame(
            'twofa_verification_ip',
            $resolver->resolve($request)[0]['name']
        );
    }

    public function testEncodedAuthenticatedTwoFactorPathAppliesUserLimiter(): void
    {
        $subject = $this->faker->uuid();
        $this->jwtConverter->method('decode')
            ->willReturn($this->buildValidPayload(['sub' => $subject]));
        $resolver = $this->createAuthTargetResolver(
            null,
            $this->createClientIdentityResolver($this->jwtConverter)
        );
        $request = Request::create('/api/2fa/set%75p', 'POST');
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        self::assertSame(
            [['name' => 'twofa_setup', 'key' => 'user:' . $subject]],
            $resolver->resolve($request)
        );
    }
}
