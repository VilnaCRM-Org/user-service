<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class SocialIdentityNotFoundException extends SocialIdentityException
{
    public const ERROR_CODE = 'SOCIAL_IDENTITY_NOT_FOUND';

    public function __construct()
    {
        parent::__construct('The provider is not linked to the user');
    }

    /**
     * @psalm-return 'SOCIAL_IDENTITY_NOT_FOUND'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.social-identity-not-found'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.social-identity-not-found';
    }
}
