<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class PasswordAlreadySetException extends DomainException
{
    public function __construct()
    {
        parent::__construct('Password is already set');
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
