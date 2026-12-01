<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitAuthTargetResolverTwoFactorEndpointsTest extends
    ApiRateLimitAuthTargetResolverTestCase
{
    public function testResolveReturnsTwoFaSetupLimiterWhenUserAuthenticated(): void
    {
        $subject = $this->faker->uuid();
        $token = $this->faker->sha256();
        $this->jwtConverter->method('decode')
            ->willReturn($this->buildValidPayload(['sub' => $subject]));

        $clientIdentityResolver = $this->createClientIdentityResolver($this->jwtConverter);
        $resolver = $this->createAuthTargetResolver(null, $clientIdentityResolver);

        $request = Request::create('/api/2fa/setup', 'POST');
        $request->headers->set('Authorization', 'Bearer ' . $token);

        $result = $resolver->resolve($request);

        self::assertCount(1, $result);
        self::assertSame('twofa_setup', $result[0]['name']);
        self::assertSame('user:' . $subject, $result[0]['key']);
    }

    public function testResolveReturnsTwoFaConfirmLimiterWhenUserAuthenticated(): void
    {
        $subject = $this->faker->uuid();
        $token = $this->faker->sha256();
        $this->jwtConverter->method('decode')
            ->willReturn($this->buildValidPayload(['sub' => $subject]));

        $clientIdentityResolver = $this->createClientIdentityResolver($this->jwtConverter);
        $resolver = $this->createAuthTargetResolver(null, $clientIdentityResolver);

        $request = Request::create('/api/2fa/confirm', 'POST');
        $request->headers->set('Authorization', 'Bearer ' . $token);

        $result = $resolver->resolve($request);

        self::assertCount(1, $result);
        self::assertSame('twofa_confirm', $result[0]['name']);
        self::assertSame('user:' . $subject, $result[0]['key']);
    }

    public function testResolveReturnsTwoFaDisableLimiterWhenUserAuthenticated(): void
    {
        $subject = $this->faker->uuid();
        $token = $this->faker->sha256();
        $this->jwtConverter->method('decode')
            ->willReturn($this->buildValidPayload(['sub' => $subject]));

        $clientIdentityResolver = $this->createClientIdentityResolver($this->jwtConverter);
        $resolver = $this->createAuthTargetResolver(null, $clientIdentityResolver);

        $request = Request::create('/api/2fa/disable', 'POST');
        $request->headers->set('Authorization', 'Bearer ' . $token);

        $result = $resolver->resolve($request);

        self::assertCount(1, $result);
        self::assertSame('twofa_disable', $result[0]['name']);
        self::assertSame('user:' . $subject, $result[0]['key']);
    }

    public function testResolveReturnsEmptyForTwoFaSetupWhenNotAuthenticated(): void
    {
        $resolver = $this->createAuthTargetResolver();
        $request = Request::create('/api/2fa/setup', 'POST');

        self::assertSame([], $resolver->resolve($request));
    }

    public function testResolveReturnsEmptyForTwoFaConfirmWhenNotAuthenticated(): void
    {
        $resolver = $this->createAuthTargetResolver();
        $request = Request::create('/api/2fa/confirm', 'POST');

        self::assertSame([], $resolver->resolve($request));
    }

    public function testResolveReturnsEmptyForTwoFaDisableWhenNotAuthenticated(): void
    {
        $resolver = $this->createAuthTargetResolver();
        $request = Request::create('/api/2fa/disable', 'POST');

        self::assertSame([], $resolver->resolve($request));
    }

    public function testResolveReturnsEmptyForTwoFaSetupWithGetMethod(): void
    {
        $subject = $this->faker->uuid();
        $token = $this->faker->sha256();
        $this->jwtConverter->method('decode')
            ->willReturn($this->buildValidPayload(['sub' => $subject]));

        $clientIdentityResolver = $this->createClientIdentityResolver($this->jwtConverter);
        $resolver = $this->createAuthTargetResolver(null, $clientIdentityResolver);

        $request = Request::create('/api/2fa/setup', 'GET');
        $request->headers->set('Authorization', 'Bearer ' . $token);

        self::assertSame([], $resolver->resolve($request));
    }

    public function testResolveReturnsEmptyForUnknownTwoFaPath(): void
    {
        $subject = $this->faker->uuid();
        $token = $this->faker->sha256();
        $this->jwtConverter->method('decode')
            ->willReturn($this->buildValidPayload(['sub' => $subject]));

        $clientIdentityResolver = $this->createClientIdentityResolver($this->jwtConverter);
        $resolver = $this->createAuthTargetResolver(null, $clientIdentityResolver);

        $request = Request::create('/api/2fa/unknown', 'POST');
        $request->headers->set('Authorization', 'Bearer ' . $token);

        self::assertSame([], $resolver->resolve($request));
    }
}
