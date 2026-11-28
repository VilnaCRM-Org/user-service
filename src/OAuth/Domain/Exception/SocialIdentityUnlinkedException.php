<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class SocialIdentityUnlinkedException extends SocialIdentityException
{
    public function __construct()
    {
        parent::__construct('The provider account was unlinked from the matching user');
    }

    /**
     * @psalm-return 'social_identity_unlinked'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return 'social_identity_unlinked';
    }

    /**
     * @psalm-return 'error.social-identity-unlinked'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.social-identity-unlinked';
    }
}
