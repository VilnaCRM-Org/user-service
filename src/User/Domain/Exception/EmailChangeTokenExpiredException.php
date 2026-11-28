<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class EmailChangeTokenExpiredException extends DomainException
{
    public function __construct()
    {
        parent::__construct('Email change token has expired');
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
