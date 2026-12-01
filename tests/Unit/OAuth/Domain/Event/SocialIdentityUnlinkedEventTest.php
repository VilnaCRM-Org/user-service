<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Event;

use App\OAuth\Domain\Event\SocialIdentityUnlinkedEvent;

final class SocialIdentityUnlinkedEventTest extends SocialIdentityDomainEventTestCase
{
    #[\Override]
    protected function eventClass(): string
    {
        return SocialIdentityUnlinkedEvent::class;
    }

    #[\Override]
    protected function expectedEventName(): string
    {
        return 'oauth.social_identity_unlinked';
    }
}
