<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class PasswordResetTokenNotFoundException extends PasswordResetException
{
    public const ERROR_CODE = 'PASSWORD_RESET_TOKEN_NOT_FOUND';

    public function __construct()
    {
        parent::__construct('Password reset token not found');
    }

    /**
     * @psalm-return 'PASSWORD_RESET_TOKEN_NOT_FOUND'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.password-reset-token-not-found'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.password-reset-token-not-found';
    }
}
