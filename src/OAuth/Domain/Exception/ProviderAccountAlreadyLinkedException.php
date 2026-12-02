<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class ProviderAccountAlreadyLinkedException extends SocialIdentityException
{
    public const ERROR_CODE = 'PROVIDER_ACCOUNT_ALREADY_LINKED';

    public function __construct()
    {
        parent::__construct('The provider account is already linked to a user');
    }

    /**
     * @psalm-return 'PROVIDER_ACCOUNT_ALREADY_LINKED'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.provider-account-already-linked'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.provider-account-already-linked';
    }
}
