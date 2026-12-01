<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlDocumentResolver;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlQueryInspector;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlQueryValueResolver;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitPayloadValueResolver;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitPayloadValueResolverNestedTest extends UnitTestCase
{
    public function testResolveNestedReturnsValueFromNestedPath(): void
    {
        $value = $this->faker->uuid();
        $request = $this->createJsonRequest(
            json_encode(
                ['variables' => ['input' => ['pendingSessionId' => $value]]],
                JSON_THROW_ON_ERROR
            )
        );

        self::assertSame($value, $this->resolveNested($request));
    }

    public function testResolveNestedReturnsNullWhenPathSegmentMissing(): void
    {
        $request = $this->createJsonRequest(
            json_encode(['variables' => []], JSON_THROW_ON_ERROR)
        );

        self::assertNull($this->resolveNested($request));
    }

    public function testResolveNestedReturnsNullWhenSegmentIsNotArray(): void
    {
        $request = $this->createJsonRequest(
            json_encode(['variables' => ['input' => 'not-an-array']], JSON_THROW_ON_ERROR)
        );

        self::assertNull($this->resolveNested($request));
    }

    public function testResolveNestedReturnsNullForMalformedJson(): void
    {
        self::assertNull($this->resolveNested($this->createJsonRequest('{not-json')));
    }

    public function testResolveNestedIgnoresValuesDeeperThanThePath(): void
    {
        $request = $this->createJsonRequest(
            json_encode(
                ['variables' => ['input' => ['deeper' => ['pendingSessionId' => 'x']]]],
                JSON_THROW_ON_ERROR
            )
        );

        self::assertNull($this->resolveNested($request));
    }

    private function resolveNested(Request $request): ?string
    {
        $resolver = new ApiRateLimitPayloadValueResolver(
            $this->createJsonSerializer(),
            new ApiRateLimitGraphQlQueryValueResolver(
                new ApiRateLimitGraphQlQueryInspector(new ApiRateLimitGraphQlDocumentResolver())
            )
        );

        return $resolver->resolveNested($request, ['variables', 'input'], ['pendingSessionId']);
    }

    private function createJsonRequest(string $content): Request
    {
        return Request::create(
            '/api/graphql',
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/json'],
            $content
        );
    }
}
