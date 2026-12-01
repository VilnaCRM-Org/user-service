<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Event;

use App\OAuth\Domain\Event\OAuthDomainEvent;
use App\OAuth\Domain\Event\SocialIdentityUnlinkedEvent;

final class SocialIdentityUnlinkedEventTest extends SocialIdentityDomainEventTestCase
{
    public function testConstructSetsProperties(): void
    {
        $userId = $this->faker->uuid();
        $provider = $this->faker->word();
        $sessionId = $this->faker->uuid();
        $eventId = $this->faker->uuid();

        $event = new SocialIdentityUnlinkedEvent(
            $userId,
            $provider,
            $sessionId,
            $eventId
        );

        $this->assertSame($userId, $event->userId);
        $this->assertSame($provider, $event->provider);
        $this->assertSame($sessionId, $event->sessionId);
        $this->assertSame($eventId, $event->eventId());
        $this->assertInstanceOf(OAuthDomainEvent::class, $event);
    }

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

    #[\Override]
    protected function extraBody(): array
    {
        return ['sessionId' => $this->faker->uuid()];
    }
}
