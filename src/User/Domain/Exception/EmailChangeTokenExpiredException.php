<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class EmailChangeTokenExpiredException extends DomainException
{
    public const ERROR_CODE = 'EMAIL_CHANGE_TOKEN_EXPIRED';

    public function __construct()
    {
        parent::__construct('Email change token has expired');
    }

    /**
     * @psalm-return 'EMAIL_CHANGE_TOKEN_EXPIRED'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.email-change-token-expired'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.email-change-token-expired';
    }
}
