<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class ProviderAccountAlreadyLinkedException extends SocialIdentityException
{
    public function __construct()
    {
        parent::__construct('The provider account is already linked to a user');
    }

    /**
     * @psalm-return 'provider_account_already_linked'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return 'provider_account_already_linked';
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
