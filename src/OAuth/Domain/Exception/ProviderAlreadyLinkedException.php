<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class ProviderAlreadyLinkedException extends SocialIdentityException
{
    public const ERROR_CODE = 'PROVIDER_ALREADY_LINKED';

    public function __construct()
    {
        parent::__construct('The user already has this provider linked');
    }

    /**
     * @psalm-return 'PROVIDER_ALREADY_LINKED'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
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
