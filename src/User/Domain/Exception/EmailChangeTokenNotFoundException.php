<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class EmailChangeTokenNotFoundException extends DomainException
{
    public const ERROR_CODE = 'EMAIL_CHANGE_TOKEN_NOT_FOUND';

    public function __construct()
    {
        parent::__construct('Email change token not found');
    }

    /**
     * @psalm-return 'EMAIL_CHANGE_TOKEN_NOT_FOUND'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.email-change-token-not-found'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.email-change-token-not-found';
    }
}
