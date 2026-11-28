<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class EmailChangeTokenNotFoundException extends DomainException
{
    public function __construct()
    {
        parent::__construct('Email change token not found');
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
