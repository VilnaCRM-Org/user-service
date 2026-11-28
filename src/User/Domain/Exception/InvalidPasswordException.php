<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class InvalidPasswordException extends DomainException
{
    public const ERROR_CODE = 'INVALID_PASSWORD';

    public function __construct()
    {
        parent::__construct('Old password is invalid');
    }

    /**
     * @psalm-return 'INVALID_PASSWORD'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.invalid-password'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.invalid-password';
    }
}
