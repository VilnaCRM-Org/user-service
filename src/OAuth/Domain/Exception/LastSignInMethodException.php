<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class LastSignInMethodException extends SocialIdentityException
{
    public const ERROR_CODE = 'LAST_SIGN_IN_METHOD';

    public function __construct()
    {
        parent::__construct('The last way to sign in cannot be removed');
    }

    /**
     * @psalm-return 'LAST_SIGN_IN_METHOD'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.last-sign-in-method'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.last-sign-in-method';
    }
}
