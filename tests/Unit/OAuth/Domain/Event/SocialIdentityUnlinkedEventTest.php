<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Event;

use App\OAuth\Domain\Event\OAuthDomainEvent;
use App\OAuth\Domain\Event\SocialIdentityUnlinkedEvent;
use App\Tests\Unit\UnitTestCase;

final class SocialIdentityUnlinkedEventTest extends UnitTestCase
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

    public function testEventNameReturnsExpectedValue(): void
    {
        $this->assertSame(
            'oauth.social_identity_unlinked',
            SocialIdentityUnlinkedEvent::eventName()
        );
    }

    public function testToPrimitivesAndFromPrimitivesRoundTrip(): void
    {
        $userId = $this->faker->uuid();
        $provider = $this->faker->word();
        $sessionId = $this->faker->uuid();
        $body = [
            'userId' => $userId,
            'provider' => $provider,
            'sessionId' => $sessionId,
        ];

        $event = SocialIdentityUnlinkedEvent::fromPrimitives(
            $body,
            $this->faker->uuid(),
            $this->faker->dateTimeThisYear()->format('Y-m-d H:i:s')
        );

        $this->assertInstanceOf(SocialIdentityUnlinkedEvent::class, $event);
        $this->assertSame($userId, $event->userId);
        $this->assertSame($provider, $event->provider);
        $this->assertSame($body, $event->toPrimitives());
    }
}
