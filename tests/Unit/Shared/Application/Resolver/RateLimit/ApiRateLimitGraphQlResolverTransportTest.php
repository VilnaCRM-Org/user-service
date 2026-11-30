<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitGraphQlResolverTransportTest extends ApiRateLimitGraphQlResolverTestCase
{
    public function testInlineEmailArgumentIsThrottledPerEmail(): void
    {
        $request = $this->createGraphQlRequest(
            'mutation { signInUser(input: {email: "Inline@Example.com", password: "x"}) { id } }',
            [],
            '198.51.100.60'
        );

        $targets = $this->createGraphQlResolver()->resolve($request);

        self::assertSame(
            [
                ['name' => 'signin_ip', 'key' => 'ip:198.51.100.60'],
                ['name' => 'signin_email', 'key' => 'email:inline@example.com'],
            ],
            $targets
        );
    }

    public function testApplicationGraphqlBodyIsThrottled(): void
    {
        $request = Request::create(
            self::GRAPHQL_ENDPOINT,
            'POST',
            [],
            [],
            [],
            ['REMOTE_ADDR' => '198.51.100.61', 'CONTENT_TYPE' => 'application/graphql'],
            'mutation { signInUser(input: {email: "raw@example.com"}) { id } }'
        );

        $byName = array_column($this->createGraphQlResolver()->resolve($request), 'key', 'name');

        self::assertSame('email:raw@example.com', $byName['signin_email']);
    }

    public function testMixedCaseGraphqlContentTypeUsesTheUrlQueryLikeTheExecutor(): void
    {
        $request = Request::create(
            self::GRAPHQL_ENDPOINT . '?' . http_build_query([
                'query' => 'mutation { signInUser(input: {email: "Url@Example.com"}) { id } }',
            ]),
            'POST',
            [],
            [],
            [],
            ['REMOTE_ADDR' => '198.51.100.64', 'CONTENT_TYPE' => 'Application/GraphQL'],
            'query { __typename }'
        );

        self::assertSame(
            [
                ['name' => 'signin_ip', 'key' => 'ip:198.51.100.64'],
                ['name' => 'signin_email', 'key' => 'email:url@example.com'],
            ],
            $this->createGraphQlResolver()->resolve($request)
        );
    }

    public function testExplicitNullVariableKeepsItsNullInsteadOfTheDefault(): void
    {
        $request = $this->createGraphQlRequest(
            'mutation($e: String = "default@example.com") '
            . '{ signInUser(input: {email: $e, password: "x"}) { id } }',
            ['e' => null],
            '198.51.100.65'
        );

        self::assertSame(
            [['name' => 'signin_ip', 'key' => 'ip:198.51.100.65']],
            $this->createGraphQlResolver()->resolve($request)
        );
    }

    public function testGetMutationIsThrottled(): void
    {
        $request = Request::create(
            self::GRAPHQL_ENDPOINT . '?' . http_build_query([
                'query' => 'mutation { refreshTokenUser(input: {}) { id } }',
            ]),
            'GET',
            [],
            [],
            [],
            ['REMOTE_ADDR' => '198.51.100.62']
        );

        self::assertSame(
            [['name' => 'refresh_token', 'key' => 'ip:198.51.100.62']],
            $this->createGraphQlResolver()->resolve($request)
        );
    }

    public function testFragmentAndAliasedMutationIsThrottled(): void
    {
        $request = $this->createGraphQlRequest(
            implode('', [
                'mutation { ...F } ',
                'fragment F on Mutation { x: confirmPasswordResetUser(input: {}) { id } }',
            ]),
            [],
            '198.51.100.63'
        );

        self::assertSame(
            [['name' => 'password_reset_confirm', 'key' => 'ip:198.51.100.63']],
            $this->createGraphQlResolver()->resolve($request)
        );
    }

    public function testTwoSignInsWithDifferentEmailsConsumeBothEmailLimiters(): void
    {
        $request = $this->createGraphQlRequest(
            implode('', [
                'mutation { a: signInUser(input: {email: "one@example.com"}) { id } ',
                'b: signInUser(input: {email: "two@example.com"}) { id } }',
            ]),
            [],
            '198.51.100.64'
        );

        $targets = $this->createGraphQlResolver()->resolve($request);

        self::assertSame(
            [
                ['name' => 'signin_ip', 'key' => 'ip:198.51.100.64'],
                ['name' => 'signin_email', 'key' => 'email:one@example.com'],
                ['name' => 'signin_ip', 'key' => 'ip:198.51.100.64'],
                ['name' => 'signin_email', 'key' => 'email:two@example.com'],
            ],
            $targets
        );
    }

    public function testSyntaxErrorReturnsNoTargets(): void
    {
        $request = $this->createGraphQlRequest('mutation { signInUser(input: ');

        self::assertSame([], $this->createGraphQlResolver()->resolve($request));
    }
}
