<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Event;

use App\OAuth\Domain\Event\SocialIdentityLinkedEvent;

final class SocialIdentityLinkedEventTest extends SocialIdentityDomainEventTestCase
{
    #[\Override]
    protected function eventClass(): string
    {
        return SocialIdentityLinkedEvent::class;
    }

    #[\Override]
    protected function expectedEventName(): string
    {
        return 'oauth.social_identity_linked';
    }
}
