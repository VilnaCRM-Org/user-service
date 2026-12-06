<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class PasswordResetTokenMismatchException extends PasswordResetException
{
    public const ERROR_CODE = 'PASSWORD_RESET_TOKEN_MISMATCH';

    public function __construct()
    {
        parent::__construct(
            'Password reset token does not belong to the specified user'
        );
    }

    /**
     * @psalm-return 'PASSWORD_RESET_TOKEN_MISMATCH'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.password-reset-token-mismatch'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.password-reset-token-mismatch';
    }
}
