<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitGraphQlResolverEncodedPathTest extends RateLimitClientTestCase
{
    public function testEncodedGraphQlPathResolvesLikeDecodedPath(): void
    {
        $resolver = $this->createGraphQlResolver();
        $query = 'mutation { refreshToken(input: {}) { clientMutationId } }';

        $plain = $this->createGraphQlRequest($query);
        $encoded = $this->createEncodedGraphQlRequest('/api/graphq%6C', $query);

        self::assertNotSame([], $resolver->resolve($plain));
        self::assertSame($resolver->resolve($plain), $resolver->resolve($encoded));
    }

    public function testEncodedApiPrefixResolvesLikeDecodedPath(): void
    {
        $resolver = $this->createGraphQlResolver();
        $request = $this->createEncodedGraphQlRequest(
            '/%61pi/graphql',
            'mutation { refreshToken(input: {}) { clientMutationId } }'
        );

        self::assertSame(
            [['name' => 'refresh_token', 'key' => 'ip:203.0.113.7']],
            $resolver->resolve($request)
        );
    }

    public function testEncodedNonGraphQlPathResolvesToNoTargets(): void
    {
        $resolver = $this->createGraphQlResolver();
        $request = $this->createEncodedGraphQlRequest(
            '/api/graphq%6Cx',
            'mutation { refreshToken(input: {}) { clientMutationId } }'
        );

        self::assertSame([], $resolver->resolve($request));
    }

    private function createEncodedGraphQlRequest(string $path, string $query): Request
    {
        return Request::create(
            $path,
            'POST',
            [],
            [],
            [],
            ['REMOTE_ADDR' => '203.0.113.7', 'CONTENT_TYPE' => 'application/json'],
            json_encode(['query' => $query], JSON_THROW_ON_ERROR)
        );
    }
}
