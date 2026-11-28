<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class SocialIdentityNotFoundException extends SocialIdentityException
{
    public function __construct()
    {
        parent::__construct('The provider is not linked to the user');
    }

    /**
     * @psalm-return 'social_identity_not_found'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return 'social_identity_not_found';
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
