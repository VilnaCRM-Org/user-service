<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class LastSignInMethodException extends SocialIdentityException
{
    public function __construct()
    {
        parent::__construct('The last way to sign in cannot be removed');
    }

    /**
     * @psalm-return 'last_sign_in_method'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return 'last_sign_in_method';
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
