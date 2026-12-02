<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class LinkSessionEndedException extends SocialIdentityException
{
    public const ERROR_CODE = 'LINK_SESSION_ENDED';

    public function __construct()
    {
        parent::__construct('The session that started the link flow has ended');
    }

    /**
     * @psalm-return 'LINK_SESSION_ENDED'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'error.link-session-ended'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.link-session-ended';
    }
}
