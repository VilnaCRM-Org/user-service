<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Event;

use App\OAuth\Domain\Event\OAuthDomainEvent;
use App\OAuth\Domain\Event\SocialIdentityLinkedEvent;
use App\Tests\Unit\UnitTestCase;

final class SocialIdentityLinkedEventTest extends UnitTestCase
{
    public function testConstructSetsProperties(): void
    {
        $userId = $this->faker->uuid();
        $provider = $this->faker->word();
        $eventId = $this->faker->uuid();

        $event = new SocialIdentityLinkedEvent(
            $userId,
            $provider,
            $eventId
        );

        $this->assertSame($userId, $event->userId);
        $this->assertSame($provider, $event->provider);
        $this->assertSame($eventId, $event->eventId());
        $this->assertInstanceOf(OAuthDomainEvent::class, $event);
    }

    public function testEventNameReturnsExpectedValue(): void
    {
        $this->assertSame('oauth.social_identity_linked', SocialIdentityLinkedEvent::eventName());
    }

    public function testToPrimitivesAndFromPrimitivesRoundTrip(): void
    {
        $userId = $this->faker->uuid();
        $provider = $this->faker->word();
        $body = [
            'userId' => $userId,
            'provider' => $provider,
        ];

        $event = SocialIdentityLinkedEvent::fromPrimitives(
            $body,
            $this->faker->uuid(),
            $this->faker->dateTimeThisYear()->format('Y-m-d H:i:s')
        );

        $this->assertInstanceOf(SocialIdentityLinkedEvent::class, $event);
        $this->assertSame($userId, $event->userId);
        $this->assertSame($provider, $event->provider);
        $this->assertSame($body, $event->toPrimitives());
    }
}
