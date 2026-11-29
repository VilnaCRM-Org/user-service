<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

/**
 * Rate limiting runs before the router, which matches routes against the
 * percent-decoded path. Matching on the same decoded form keeps the limiter
 * and the router in agreement about which endpoint a request targets.
 */
final readonly class ApiRateLimitPathResolver
{
    public function resolve(Request $request): string
    {
        return rawurldecode($request->getPathInfo());
    }
}
