<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlPayloadResolver;
use App\Tests\Unit\UnitTestCase;
use PHPUnit\Framework\Attributes\DataProvider;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\Serializer\Encoder\JsonEncoder;

final class ApiRateLimitGraphQlPayloadResolverScalarVariablesTest extends UnitTestCase
{
    /**
     * @return iterable<string, array{string}>
     */
    public static function scalarJsonProvider(): iterable
    {
        yield 'integer' => ['5'];
        yield 'boolean' => ['true'];
        yield 'string' => ['"text"'];
    }

    #[DataProvider('scalarJsonProvider')]
    public function testVariablesDecodingToScalarAreIgnored(string $variables): void
    {
        $query = '{ users { id } }';
        $request = Request::create('/api/graphql', 'GET', [
            'query' => $query,
            'variables' => $variables,
        ]);
        $resolver = new ApiRateLimitGraphQlPayloadResolver(new JsonEncoder());

        self::assertSame(['query' => $query], $resolver->resolve($request));
        self::assertSame([], $resolver->resolveVariables($request));
    }
}
