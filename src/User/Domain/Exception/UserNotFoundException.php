<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class UserNotFoundException extends DomainException
{
    public const ERROR_CODE = 'USER_NOT_FOUND';

    public function __construct()
    {
        parent::__construct('User not found');
    }

    /**
     * @psalm-return 'USER_NOT_FOUND'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.user-not-found'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.user-not-found';
    }
}
