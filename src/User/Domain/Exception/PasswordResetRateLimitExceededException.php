<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class PasswordResetRateLimitExceededException extends PasswordResetException
{
    public const ERROR_CODE = 'PASSWORD_RESET_RATE_LIMITED';

    public function __construct()
    {
        parent::__construct(
            'Password reset rate limit exceeded. Please try again later.'
        );
    }

    /**
     * @psalm-return 'PASSWORD_RESET_RATE_LIMITED'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.password-reset-rate-limit-exceeded'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.password-reset-rate-limit-exceeded';
    }
}
