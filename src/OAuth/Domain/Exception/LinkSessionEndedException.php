<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

final class LinkSessionEndedException extends SocialIdentityException
{
    public function __construct()
    {
        parent::__construct('The session that started the link flow has ended');
    }

    /**
     * @psalm-return 'link_session_ended'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return 'link_session_ended';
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
