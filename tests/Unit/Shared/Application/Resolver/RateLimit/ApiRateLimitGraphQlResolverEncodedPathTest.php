<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitGraphQlResolverEncodedPathTest extends ApiRateLimitEncodedPathTestCase
{
    public function testEncodedGraphQlPathResolvesLikeDecodedPath(): void
    {
        $resolver = $this->createGraphQlResolver();
        $query = 'mutation { refreshTokenUser(input: {}) { clientMutationId } }';

        $plain = $this->createGraphQlMutationRequest($query);
        $encoded = $this->createEncodedGraphQlRequest('/api/graphq%6C', $query);

        self::assertNotSame([], $resolver->resolve($plain));
        self::assertSame($resolver->resolve($plain), $resolver->resolve($encoded));
    }

    public function testEncodedApiPrefixResolvesLikeDecodedPath(): void
    {
        $resolver = $this->createGraphQlResolver();
        $request = $this->createEncodedGraphQlRequest(
            '/%61pi/graphql',
            'mutation { refreshTokenUser(input: {}) { clientMutationId } }'
        );

        self::assertSame(
            [['name' => 'refresh_token', 'key' => 'ip:203.0.113.7']],
            $resolver->resolve($request)
        );
    }

    public function testEncodedGraphQlPathAppliesTwoFactorLimiters(): void
    {
        $request = $this->createEncodedGraphQlRequest(
            '/api/graphq%6C',
            'mutation { completeTwoFactorUser(input: {}) { clientMutationId } }'
        );

        self::assertSame(
            [['name' => 'twofa_verification_ip', 'key' => 'ip:203.0.113.7']],
            $this->createGraphQlResolver()->resolve($request)
        );
    }

    public function testEncodedNonGraphQlPathResolvesToNoTargets(): void
    {
        $resolver = $this->createGraphQlResolver();
        $request = $this->createEncodedGraphQlRequest(
            '/api/graphq%6Cx',
            'mutation { refreshTokenUser(input: {}) { clientMutationId } }'
        );

        self::assertSame([], $resolver->resolve($request));
    }

    private function createEncodedGraphQlRequest(string $path, string $query): Request
    {
        return $this->createEncodedPathRequest(
            $path,
            'POST',
            json_encode(['query' => $query], JSON_THROW_ON_ERROR),
            '203.0.113.7'
        );
    }
}
