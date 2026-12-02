<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlDocumentResolver;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlQueryInspector;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlQueryValueResolver;
use App\Tests\Unit\UnitTestCase;

final class ApiRateLimitGraphQlQueryValueResolverTest extends UnitTestCase
{
    public function testReturnsNullWhenQueryIsMissing(): void
    {
        self::assertNull($this->resolver()->resolve(['email' => 'a@b.c'], ['email']));
    }

    public function testReturnsNullWhenQueryIsNotAString(): void
    {
        self::assertNull($this->resolver()->resolve(['query' => ['x']], ['email']));
    }

    public function testReturnsInlineArgumentValue(): void
    {
        $email = $this->faker->email();
        $query = sprintf('mutation { m(input: { email: "%s" }) { ok } }', $email);

        self::assertSame($email, $this->resolver()->resolve(['query' => $query], ['email']));
    }

    public function testReturnsValueOfArgumentVariableWithDifferentName(): void
    {
        $email = $this->faker->email();
        $query = 'mutation($e: String!) { m(input: { email: $e }) { ok } }';

        self::assertSame(
            $email,
            $this->resolver()->resolve(
                ['query' => $query, 'variables' => ['e' => $email]],
                ['email']
            )
        );
    }

    public function testReturnsNullWhenVariablesAreNotAnArrayAndNoInlineValue(): void
    {
        $query = 'mutation($e: String!) { m(input: { email: $e }) { ok } }';

        self::assertNull(
            $this->resolver()->resolve(['query' => $query, 'variables' => 'x'], ['email'])
        );
    }

    public function testFallsBackToRegexInlineValueForInvalidGraphQl(): void
    {
        $value = $this->faker->word();
        $query = sprintf('mutation { m(input: { client.id: "%s" }) { ok } ', $value);

        self::assertSame($value, $this->resolver()->resolve(['query' => $query], ['client.id']));
    }

    public function testFallsBackToRegexVariableForInvalidGraphQl(): void
    {
        $email = $this->faker->email();
        $query = 'mutation($e: String!) { m(input: { email: $e }) { ok } ';

        self::assertSame(
            $email,
            $this->resolver()->resolve(
                ['query' => $query, 'variables' => ['e' => $email]],
                ['email']
            )
        );
    }

    public function testFallbackReturnsNullWhenVariableIsEmpty(): void
    {
        $query = 'mutation($e: String!) { m(input: { email: $e }) { ok } ';

        self::assertNull(
            $this->resolver()->resolve(['query' => $query, 'variables' => ['e' => '']], ['email'])
        );
    }

    private function resolver(): ApiRateLimitGraphQlQueryValueResolver
    {
        return new ApiRateLimitGraphQlQueryValueResolver(
            new ApiRateLimitGraphQlQueryInspector(new ApiRateLimitGraphQlDocumentResolver())
        );
    }
}
