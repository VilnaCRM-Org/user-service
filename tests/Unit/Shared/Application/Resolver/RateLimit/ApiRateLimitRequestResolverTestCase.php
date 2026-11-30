<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

/**
 * Groups the request resolver tests under one parent, so that the shared rate-limit
 * test case keeps a balanced class hierarchy.
 */
abstract class ApiRateLimitRequestResolverTestCase extends RateLimitClientTestCase
{
}
