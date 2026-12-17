<?php

declare(strict_types=1);

namespace App\Shared\Application\Resolver;

use App\User\Domain\Entity\User;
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
    /**
     * The matching keys are the `User::TWO_FACTOR_*_MESSAGE` constants: throw sites
     * reference them, so a reworded message cannot silently drop its code.
     */
    private const MESSAGE_CODES = [
        User::TWO_FACTOR_CODE_INVALID_MESSAGE => 'TWO_FACTOR_CODE_INVALID',
        User::TWO_FACTOR_SESSION_EXPIRED_MESSAGE => 'TWO_FACTOR_SESSION_EXPIRED',
        User::TWO_FACTOR_SETUP_NOT_INITIATED_MESSAGE => 'TWO_FACTOR_SETUP_NOT_INITIATED',
        User::TWO_FACTOR_NOT_ENABLED_MESSAGE => 'TWO_FACTOR_NOT_ENABLED',
        User::TWO_FACTOR_ALREADY_ENABLED_MESSAGE => 'TWO_FACTOR_ALREADY_ENABLED',
        User::TWO_FACTOR_REAUTH_REQUIRED_MESSAGE => 'REAUTHENTICATION_REQUIRED',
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
