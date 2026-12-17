<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Resolver\RateLimit\ApiRateLimitPathResolver;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitPathResolverTest extends UnitTestCase
{
    public function testResolveReturnsPlainPathUnchanged(): void
    {
        $resolver = new ApiRateLimitPathResolver();

        self::assertSame(
            '/api/users/confirm',
            $resolver->resolve(Request::create('/api/users/confirm'))
        );
    }

    public function testResolveDecodesPercentEncodedCharacters(): void
    {
        $resolver = new ApiRateLimitPathResolver();

        self::assertSame(
            '/api/graphql',
            $resolver->resolve(Request::create('/%61pi/graphq%6C'))
        );
    }

    public function testResolveDoesNotTurnPlusIntoSpace(): void
    {
        $resolver = new ApiRateLimitPathResolver();

        self::assertSame(
            '/api/a+b',
            $resolver->resolve(Request::create('/api/a+b'))
        );
    }

    public function testResolveKeepsDuplicateSlashes(): void
    {
        $resolver = new ApiRateLimitPathResolver();

        self::assertSame(
            '/api//users',
            $resolver->resolve(Request::create('/api//users'))
        );
    }
}
