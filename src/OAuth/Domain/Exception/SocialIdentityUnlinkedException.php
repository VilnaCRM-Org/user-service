<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class SocialIdentityUnlinkedException extends SocialIdentityException
{
    public const ERROR_CODE = 'SOCIAL_IDENTITY_UNLINKED';

    public function __construct()
    {
        parent::__construct('The provider account was unlinked from the matching user');
    }

    /**
     * @psalm-return 'SOCIAL_IDENTITY_UNLINKED'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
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
