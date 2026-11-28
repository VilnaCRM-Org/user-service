<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class ProviderAlreadyLinkedException extends SocialIdentityException
{
    public function __construct()
    {
        parent::__construct('The user already has this provider linked');
    }

    /**
     * @psalm-return 'provider_already_linked'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return 'provider_already_linked';
    }

    /**
     * @psalm-return 'error.provider-already-linked'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.provider-already-linked';
    }
}
