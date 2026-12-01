<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class PasswordResetTokenExpiredException extends PasswordResetException
{
    public const ERROR_CODE = 'PASSWORD_RESET_TOKEN_EXPIRED';

    public function __construct()
    {
        parent::__construct('Password reset token has expired');
    }

    /**
     * @psalm-return 'PASSWORD_RESET_TOKEN_EXPIRED'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.password-reset-token-expired'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.password-reset-token-expired';
    }
}
