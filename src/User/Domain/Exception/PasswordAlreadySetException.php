<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class PasswordAlreadySetException extends DomainException
{
    public const ERROR_CODE = 'PASSWORD_ALREADY_SET';

    public function __construct()
    {
        parent::__construct('Password is already set');
    }

    /**
     * @psalm-return 'PASSWORD_ALREADY_SET'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.password-already-set'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.password-already-set';
    }
}
