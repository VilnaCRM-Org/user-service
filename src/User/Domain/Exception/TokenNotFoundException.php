<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class TokenNotFoundException extends DomainException
{
    public const ERROR_CODE = 'CONFIRMATION_TOKEN_NOT_FOUND';

    public function __construct()
    {
        parent::__construct('Token not found');
    }

    /**
     * @psalm-return 'CONFIRMATION_TOKEN_NOT_FOUND'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.token-not-found'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.token-not-found';
    }
}
