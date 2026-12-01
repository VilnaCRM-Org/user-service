<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Event;

use App\OAuth\Domain\Event\OAuthDomainEvent;
use App\OAuth\Domain\Event\SocialIdentityDomainEvent;
use App\Tests\Unit\UnitTestCase;

abstract class SocialIdentityDomainEventTestCase extends UnitTestCase
{
    /** @return class-string<SocialIdentityDomainEvent> */
    abstract protected function eventClass(): string;

    abstract protected function expectedEventName(): string;

    final public function testEventNameReturnsExpectedValue(): void
    {
        $eventClass = $this->eventClass();

        $this->assertSame($this->expectedEventName(), $eventClass::eventName());
    }

    final public function testConstructSetsProperties(): void
    {
        $eventClass = $this->eventClass();
        $userId = $this->faker->uuid();
        $provider = $this->faker->word();
        $sessionId = $this->faker->uuid();
        $eventId = $this->faker->uuid();

        $event = new $eventClass($userId, $provider, $sessionId, $eventId);

        $this->assertSame($userId, $event->userId);
        $this->assertSame($provider, $event->provider);
        $this->assertSame($sessionId, $event->sessionId);
        $this->assertSame($eventId, $event->eventId());
        $this->assertInstanceOf(OAuthDomainEvent::class, $event);
    }

    final public function testToPrimitivesAndFromPrimitivesRoundTrip(): void
    {
        $eventClass = $this->eventClass();
        $body = [
            'userId' => $this->faker->uuid(),
            'provider' => $this->faker->word(),
            'sessionId' => $this->faker->uuid(),
        ];
        $eventId = $this->faker->uuid();
        $occurredOn = $this->faker->dateTimeThisYear()->format('Y-m-d H:i:s');

        $event = $eventClass::fromPrimitives($body, $eventId, $occurredOn);

        $this->assertInstanceOf($eventClass, $event);
        $this->assertSame($body['userId'], $event->userId);
        $this->assertSame($body['provider'], $event->provider);
        $this->assertSame($body['sessionId'], $event->sessionId);
        $this->assertSame($eventId, $event->eventId());
        $this->assertSame($occurredOn, $event->occurredOn());
        $this->assertSame($body, $event->toPrimitives());
    }
}
