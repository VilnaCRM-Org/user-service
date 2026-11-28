<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver;

use Symfony\Component\HttpKernel\Exception\HttpExceptionInterface;

/**
 * Maps an HTTP exception thrown in a GraphQL operation to a stable error code.
 *
 * A known message wins, so that a client can tell apart two errors that share
 * a status. Every other exception falls back to a code derived from its
 * status, so a new HTTP exception never reaches a client without a code.
 */
final class HttpExceptionErrorCodeResolver
{
    private const MESSAGE_CODES = [
        'Invalid two-factor code.' => 'TWO_FACTOR_CODE_INVALID',
        'Invalid or expired two-factor session.' => 'TWO_FACTOR_SESSION_EXPIRED',
        'Two-factor setup not initiated.' => 'TWO_FACTOR_SETUP_NOT_INITIATED',
        'Two-factor authentication is not enabled.' => 'TWO_FACTOR_NOT_ENABLED',
        'Two-factor authentication is already enabled.' => 'TWO_FACTOR_ALREADY_ENABLED',
        'Re-authentication required.' => 'REAUTHENTICATION_REQUIRED',
    ];

    private const STATUS_CODES = [
        400 => 'BAD_REQUEST',
        401 => 'UNAUTHORIZED',
        403 => 'FORBIDDEN',
        404 => 'NOT_FOUND',
        409 => 'CONFLICT',
        422 => 'UNPROCESSABLE_ENTITY',
        429 => 'TOO_MANY_REQUESTS',
    ];

    private const CLIENT_ERROR_CODE = 'CLIENT_ERROR';
    private const SERVER_ERROR_CODE = 'SERVER_ERROR';
    private const FIRST_SERVER_ERROR_STATUS = 500;

    public function resolve(HttpExceptionInterface $exception): string
    {
        return self::MESSAGE_CODES[$exception->getMessage()]
            ?? self::STATUS_CODES[$exception->getStatusCode()]
            ?? $this->fallbackByStatusClass($exception->getStatusCode());
    }

    private function fallbackByStatusClass(int $status): string
    {
        if ($status >= self::FIRST_SERVER_ERROR_STATUS) {
            return self::SERVER_ERROR_CODE;
        }

        return self::CLIENT_ERROR_CODE;
    }
}
