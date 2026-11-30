<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\DTO\GraphQlOperationParameters;
use App\Shared\Application\Resolver\RateLimit\GraphQlRequestParameterResolver;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\Serializer\Encoder\JsonDecode;
use Symfony\Component\Serializer\Serializer;

final class GraphQlRequestParameterResolverTest extends UnitTestCase
{
    private const QUERY = 'mutation { signOutUser(input: {}) { id } }';

    public function testGetRequestIgnoresTheBodyAndKeepsUrlParameters(): void
    {
        $request = $this->request('GET', 'application/json', '{"query":"{ body }"}', [
            'query' => self::QUERY,
            'operationName' => 'Op',
        ]);

        self::assertEquals(
            new GraphQlOperationParameters(self::QUERY, [], 'Op'),
            $this->resolver()->resolve($request)
        );
    }

    public function testGetRequestIgnoresAGraphQlBody(): void
    {
        $request = $this->request(
            'GET',
            'application/graphql',
            '{ body }',
            ['query' => self::QUERY]
        );

        self::assertSame(self::QUERY, $this->resolver()->resolve($request)?->query);
    }

    public function testUndecodableJsonBodyYieldsNull(): void
    {
        $request = $this->request('POST', 'application/json', '{broken', ['query' => self::QUERY]);

        self::assertNull($this->resolver()->resolve($request));
    }

    public function testScalarJsonBodyYieldsNull(): void
    {
        $request = $this->request('POST', 'application/json', '"text"', ['query' => self::QUERY]);

        self::assertNull($this->resolver()->resolve($request));
    }

    public function testMixedCaseGraphQlMediaTypeIsNotAGraphQlBody(): void
    {
        $request = $this->request(
            'POST',
            'Application/GraphQL',
            'query { __typename }',
            ['query' => self::QUERY]
        );

        self::assertSame(self::QUERY, $this->resolver()->resolve($request)?->query);
    }

    public function testGraphQlMediaTypeIsMatchedWithPaddingAndParameters(): void
    {
        $request = $this->request('POST', ' application/graphql ; charset=utf-8', self::QUERY);

        self::assertSame(self::QUERY, $this->resolver()->resolve($request)?->query);
    }

    public function testGraphQlMediaTypeWithParameterIsMatched(): void
    {
        $request = $this->request('POST', 'application/graphql;charset=utf-8', self::QUERY);

        self::assertSame(self::QUERY, $this->resolver()->resolve($request)?->query);
    }

    public function testGraphQlMediaTypeIsMatchedExactly(): void
    {
        $request = $this->request('POST', 'application/graphql', self::QUERY);

        self::assertSame(self::QUERY, $this->resolver()->resolve($request)?->query);
    }

    public function testPaddedGraphQlMediaTypeWithoutParametersIsNotAGraphQlBody(): void
    {
        $request = $this->request(
            'POST',
            ' application/graphql',
            'query { __typename }',
            ['query' => self::QUERY]
        );

        self::assertSame(self::QUERY, $this->resolver()->resolve($request)?->query);
    }

    public function testJsonIsDecodedAssociatively(): void
    {
        $serializer = $this->createMock(Serializer::class);
        $serializer->method('decode')->willReturnCallback(
            static fn (string $data, string $format, array $context): mixed => json_decode(
                $data,
                $context[JsonDecode::ASSOCIATIVE] ?? false
            )
        );
        $request = $this->request('POST', 'application/json', json_encode([
            'query' => self::QUERY,
            'variables' => '{"input":{"email":"a@b.c"}}',
        ], JSON_THROW_ON_ERROR));

        self::assertSame(
            ['input' => ['email' => 'a@b.c']],
            (new GraphQlRequestParameterResolver($serializer))->resolve($request)?->variables
        );
    }

    private function resolver(): GraphQlRequestParameterResolver
    {
        return new GraphQlRequestParameterResolver($this->createJsonSerializer());
    }

    /**
     * @param array<string, string> $urlParameters
     */
    private function request(
        string $method,
        string $contentType,
        string $content,
        array $urlParameters = []
    ): Request {
        return Request::create(
            '/api/graphql?' . http_build_query($urlParameters),
            $method,
            [],
            [],
            [],
            ['CONTENT_TYPE' => $contentType],
            $content
        );
    }
}
