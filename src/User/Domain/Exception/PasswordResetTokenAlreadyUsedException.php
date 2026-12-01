<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class PasswordResetTokenAlreadyUsedException extends PasswordResetException
{
    public const ERROR_CODE = 'PASSWORD_RESET_TOKEN_ALREADY_USED';

    public function __construct()
    {
        parent::__construct('Password reset token has already been used');
    }

    /**
     * @psalm-return 'PASSWORD_RESET_TOKEN_ALREADY_USED'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.password-reset-token-already-used'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.password-reset-token-already-used';
    }
}
