<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use Symfony\Component\HttpFoundation\Request;

abstract class ApiRateLimitEncodedPathTestCase extends RateLimitClientTestCase
{
    protected const CLIENT_IP = '203.0.113.9';

    protected function createEncodedPathRequest(
        string $path,
        string $method,
        ?string $body = null,
        string $clientIp = self::CLIENT_IP
    ): Request {
        return Request::create(
            $path,
            $method,
            [],
            [],
            [],
            ['REMOTE_ADDR' => $clientIp, 'CONTENT_TYPE' => 'application/json'],
            $body
        );
    }
}
