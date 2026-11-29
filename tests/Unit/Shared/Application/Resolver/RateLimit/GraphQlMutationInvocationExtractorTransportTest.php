<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\GraphQlFieldInputResolver;
use App\Shared\Application\Resolver\RateLimit\GraphQlMutationInvocationExtractor;
use App\Shared\Application\Resolver\RateLimit\GraphQlRequestParameterResolver;
use App\Shared\Application\Resolver\RateLimit\GraphQlRootFieldCollector;
use App\Tests\Unit\UnitTestCase;
use GraphQL\Language\AST\DocumentNode;
use GraphQL\Language\Parser;
use Symfony\Component\HttpFoundation\Request;

final class GraphQlMutationInvocationExtractorTransportTest extends UnitTestCase
{
    private const ENDPOINT = '/api/graphql';

    private GraphQlMutationInvocationExtractor $extractor;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->extractor = new GraphQlMutationInvocationExtractor(
            new GraphQlRequestParameterResolver($this->createJsonSerializer()),
            new GraphQlRootFieldCollector(),
            new GraphQlFieldInputResolver(),
            Parser::parse(...),
        );
    }

    public function testApplicationGraphqlBodyIsUsedAsQuery(): void
    {
        $request = Request::create(
            self::ENDPOINT,
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/graphql'],
            'mutation { signInUser(input: {email: "g@b.c"}) { id } }'
        );

        self::assertSame('g@b.c', $this->extractor->extract($request)[0]->input['email']);
    }

    public function testUrlQueryParametersAreUsedForPost(): void
    {
        $request = Request::create(
            self::ENDPOINT . '?' . http_build_query([
                'query' => 'mutation($i: X!) { signInUser(input: $i) { id } }',
                'variables' => '{"i":{"email":"u@b.c"}}',
            ]),
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'text/plain'],
            ''
        );

        self::assertSame('u@b.c', $this->extractor->extract($request)[0]->input['email']);
    }

    public function testJsonBodyOverridesUrlQueryParameters(): void
    {
        $request = Request::create(
            self::ENDPOINT . '?' . http_build_query([
                'query' => 'mutation { signOutUser(input: {}) { id } }',
                'operationName' => 'Url',
            ]),
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/json'],
            json_encode([
                'query' => 'mutation Body { refreshTokenUser(input: {}) { id } }',
                'operationName' => 'Body',
            ], JSON_THROW_ON_ERROR)
        );

        self::assertSame('refreshTokenUser', $this->extractor->extract($request)[0]->field);
    }

    public function testUrlQueryIsKeptWhenJsonBodyOmitsIt(): void
    {
        $request = Request::create(
            self::ENDPOINT . '?' . http_build_query([
                'query' => 'mutation($i: X!) { signInUser(input: $i) { id } }',
                'variables' => '{"i":{"email":"k@b.c"}}',
            ]),
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/json'],
            '{}'
        );

        self::assertSame('k@b.c', $this->extractor->extract($request)[0]->input['email']);
    }

    public function testGetRequestMutationIsExtracted(): void
    {
        $request = Request::create(
            self::ENDPOINT . '?' . http_build_query([
                'query' => 'mutation { signInUser(input: {email: "get@b.c"}) { id } }',
            ]),
            'GET'
        );

        self::assertSame('get@b.c', $this->extractor->extract($request)[0]->input['email']);
    }

    public function testMultipartOperationsFieldIsUsed(): void
    {
        $request = Request::create(
            self::ENDPOINT,
            'POST',
            [
                'operations' => json_encode([
                    'query' => 'mutation { signInUser(input: {email: "m@b.c"}) { id } }',
                ], JSON_THROW_ON_ERROR),
                'map' => '{}',
            ],
            [],
            [],
            ['CONTENT_TYPE' => 'multipart/form-data; boundary=x']
        );

        self::assertSame('m@b.c', $this->extractor->extract($request)[0]->input['email']);
    }

    public function testMultipartWithoutOperationsYieldsNothing(): void
    {
        $request = Request::create(
            self::ENDPOINT,
            'POST',
            ['map' => '{}'],
            [],
            [],
            ['CONTENT_TYPE' => 'multipart/form-data; boundary=x']
        );

        self::assertSame([], $this->extractor->extract($request));
    }

    public function testInvalidJsonBodyYieldsNothing(): void
    {
        $request = Request::create(
            self::ENDPOINT,
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/json'],
            'not-json'
        );

        self::assertSame([], $this->extractor->extract($request));
    }

    public function testInjectedParserReceivesTheQueryWithoutLocations(): void
    {
        $calls = [];
        $extractor = new GraphQlMutationInvocationExtractor(
            new GraphQlRequestParameterResolver($this->createJsonSerializer()),
            new GraphQlRootFieldCollector(),
            new GraphQlFieldInputResolver(),
            static function (string $query, array $options) use (&$calls): DocumentNode {
                $calls[] = [$query, $options];

                return Parser::parse($query, $options);
            },
        );
        $query = 'mutation { signInUser(input: {email: "s@b.c"}) { id } }';
        $request = $this->graphqlBodyRequest($query);

        self::assertSame('s@b.c', $extractor->extract($request)[0]->input['email']);
        self::assertSame([[$query, ['noLocation' => true]]], $calls);
    }

    public function testGraphqlBodyReplacesTheUrlQuery(): void
    {
        $request = Request::create(
            self::ENDPOINT . '?' . http_build_query([
                'query' => 'mutation { refreshTokenUser(input: {}) { id } }',
            ]),
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/graphql'],
            'mutation { signInUser(input: {email: "b@b.c"}) { id } }'
        );

        $invocations = $this->extractor->extract($request);

        self::assertCount(1, $invocations);
        self::assertSame('signInUser', $invocations[0]->field);
    }

    public function testJsonQueryReplacesTheUrlQueryAndKeepsUrlVariablesOtherwise(): void
    {
        $request = Request::create(
            self::ENDPOINT . '?' . http_build_query([
                'query' => 'mutation { refreshTokenUser(input: {}) { id } }',
                'variables' => '{"i":{"email":"v@b.c"}}',
            ]),
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/json'],
            '{"query":"mutation($i: X!) { signInUser(input: $i) { id } }"}'
        );

        $invocations = $this->extractor->extract($request);

        self::assertSame('signInUser', $invocations[0]->field);
        self::assertSame('v@b.c', $invocations[0]->input['email']);
    }

    public function testMalformedUrlVariablesAreTreatedAsEmpty(): void
    {
        $request = Request::create(
            self::ENDPOINT . '?' . http_build_query([
                'query' => 'mutation($i: X!) { signInUser(input: $i) { id } }',
                'variables' => '{broken',
            ]),
            'GET'
        );

        self::assertSame([], $this->extractor->extract($request)[0]->input);
    }

    public function testNonStringUrlParametersAreIgnored(): void
    {
        $arrayQuery = Request::create(self::ENDPOINT . '?query[]=x', 'GET');
        $arrayOperation = Request::create(
            self::ENDPOINT . '?' . http_build_query([
                'query' => 'mutation { signInUser(input: {email: "o@b.c"}) { id } }',
                'operationName' => ['x'],
            ]),
            'GET'
        );

        self::assertSame([], $this->extractor->extract($arrayQuery));
        self::assertSame('o@b.c', $this->extractor->extract($arrayOperation)[0]->input['email']);
    }

    private function graphqlBodyRequest(string $query): Request
    {
        return Request::create(
            self::ENDPOINT,
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/graphql'],
            $query
        );
    }
}
