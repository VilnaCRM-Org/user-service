<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\DTO\GraphQlMutationInvocation;
use App\Shared\Application\DTO\GraphQlMutationInvocations;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitClientIdentityResolver;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlDocumentResolver;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlQueryInspector;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlQueryValueResolver;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlResolver;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitPathResolver;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitPayloadValueResolver;
use App\Shared\Application\Resolver\RateLimit\GraphQlFieldInputResolver;
use App\Shared\Application\Resolver\RateLimit\GraphQlMutationInvocationExtractor;
use App\Shared\Application\Resolver\RateLimit\GraphQlRequestParameterResolver;
use App\Shared\Application\Resolver\RateLimit\GraphQlRootFieldCollector;
use App\Shared\Application\Resolver\RateLimit\PendingTwoFactorUserResolver;
use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use GraphQL\Language\AST\DocumentNode;
use GraphQL\Language\Parser;
use Symfony\Component\HttpFoundation\Request;

final class GraphQlMutationInvocationParseOnceTest extends UnitTestCase
{
    private const INVOCATIONS_ATTRIBUTE = '_graphql_rate_limit_invocations';

    private int $parseCalls = 0;

    public function testBothRateLimitPhasesParseTheBodyOnce(): void
    {
        $request = $this->graphQlRequest(
            'mutation { completeTwoFactorUser(input: {pendingSessionId: "s-1"}) { id } }'
        );
        $resolver = $this->createResolver($this->createExtractor());

        $resolver->resolve($request);
        $resolver->resolveDeferred($request);

        self::assertSame(1, $this->parseCalls);
    }

    public function testRepeatedExtractionReturnsTheSameInvocations(): void
    {
        $extractor = $this->createExtractor();
        $request = $this->graphQlRequest('mutation { signOutUser(input: {}) { id } }');

        $first = $extractor->extract($request);

        self::assertCount(1, $first);
        self::assertEquals($first, $extractor->extract($request));
        self::assertSame(1, $this->parseCalls);
    }

    public function testAnUnparsableBodyIsNotParsedAgain(): void
    {
        $extractor = $this->createExtractor();
        $request = $this->graphQlRequest('mutation { signInUser(input: ');

        self::assertSame([], $extractor->extract($request));
        self::assertSame([], $extractor->extract($request));
        self::assertSame(1, $this->parseCalls);
    }

    public function testAForeignScalarAttributeValueIsReplacedByParsing(): void
    {
        $this->assertForeignAttributeValueIsReplaced('tampered');
    }

    public function testAForeignRawListAttributeValueIsReplacedByParsing(): void
    {
        $this->assertForeignAttributeValueIsReplaced(
            [new GraphQlMutationInvocation('signInUser', [])]
        );
    }

    public function testEachRequestIsParsedSeparately(): void
    {
        $extractor = $this->createExtractor();
        $query = 'mutation { signOutUser(input: {}) { id } }';

        $extractor->extract($this->graphQlRequest($query));
        $extractor->extract($this->graphQlRequest($query));

        self::assertSame(2, $this->parseCalls);
    }

    private function assertForeignAttributeValueIsReplaced(mixed $foreignValue): void
    {
        $extractor = $this->createExtractor();
        $request = $this->graphQlRequest('mutation { signOutUser(input: {}) { id } }');
        $request->attributes->set(self::INVOCATIONS_ATTRIBUTE, $foreignValue);

        $invocations = $extractor->extract($request);

        self::assertCount(1, $invocations);
        self::assertSame('signOutUser', $invocations[0]->field);
        self::assertEquals(
            new GraphQlMutationInvocations($invocations),
            $request->attributes->get(self::INVOCATIONS_ATTRIBUTE)
        );
        self::assertSame(1, $this->parseCalls);
    }

    private function createExtractor(): GraphQlMutationInvocationExtractor
    {
        return new GraphQlMutationInvocationExtractor(
            new GraphQlRequestParameterResolver($this->createJsonSerializer()),
            new GraphQlRootFieldCollector(),
            new GraphQlFieldInputResolver(),
            function (string $source, array $options): DocumentNode {
                ++$this->parseCalls;

                return Parser::parse($source, $options);
            },
        );
    }

    private function createResolver(
        GraphQlMutationInvocationExtractor $extractor
    ): ApiRateLimitGraphQlResolver {
        return new ApiRateLimitGraphQlResolver(
            $extractor,
            new ApiRateLimitClientIdentityResolver(
                new ApiRateLimitPayloadValueResolver(
                    $this->createJsonSerializer(),
                    new ApiRateLimitGraphQlQueryValueResolver(
                        new ApiRateLimitGraphQlQueryInspector(
                            new ApiRateLimitGraphQlDocumentResolver()
                        )
                    )
                ),
                null
            ),
            new ApiRateLimitPathResolver(),
            new PendingTwoFactorUserResolver(
                $this->createStub(PendingTwoFactorRepositoryInterface::class)
            ),
        );
    }

    private function graphQlRequest(string $query): Request
    {
        return Request::create(
            '/api/graphql',
            'POST',
            [],
            [],
            [],
            ['CONTENT_TYPE' => 'application/json'],
            json_encode(['query' => $query], JSON_THROW_ON_ERROR)
        );
    }
}
