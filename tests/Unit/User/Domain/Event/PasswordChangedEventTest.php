<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Event;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Event\PasswordChangedEvent;

final class PasswordChangedEventTest extends UnitTestCase
{
    public function testCreateEvent(): void
    {
        $userId = $this->faker->uuid();
        $email = $this->faker->email();
        $eventId = $this->faker->uuid();

        $event = new PasswordChangedEvent($userId, $email, $eventId);

        $this->assertEquals($userId, $event->userId);
        $this->assertEquals($email, $event->email);
    }

    public function testFromPrimitivesAndToPrimitives(): void
    {
        $userId = $this->faker->uuid();
        $email = $this->faker->email();
        $eventId = $this->faker->uuid();
        $occurredOn = $this->faker->date();

        $event = new PasswordChangedEvent($userId, $email, $eventId, $occurredOn);

        $serializedEvent = $event->toPrimitives();
        $deserializedEvent = PasswordChangedEvent::fromPrimitives(
            $serializedEvent,
            $eventId,
            $occurredOn
        );

        $this->assertEquals($event, $deserializedEvent);
    }

    public function testFromPrimitivesToleratesAnEventSerializedWithoutUserId(): void
    {
        $email = $this->faker->email();
        $eventId = $this->faker->uuid();
        $occurredOn = $this->faker->date();

        $event = PasswordChangedEvent::fromPrimitives(
            ['email' => $email],
            $eventId,
            $occurredOn
        );

        $this->assertNull($event->userId);
        $this->assertSame($email, $event->email);
        $this->assertSame(['userId' => null, 'email' => $email], $event->toPrimitives());
    }

    public function testEventName(): void
    {
        $this->assertEquals(
            'password.changed',
            PasswordChangedEvent::eventName()
        );
    }

    public function testOccurredOn(): void
    {
        $userId = $this->faker->uuid();
        $email = $this->faker->email();
        $eventId = $this->faker->uuid();
        $occurredOn = $this->faker->date();

        $event = new PasswordChangedEvent($userId, $email, $eventId, $occurredOn);

        $this->assertEquals($occurredOn, $event->occurredOn());
    }

    public function testEventId(): void
    {
        $userId = $this->faker->uuid();
        $email = $this->faker->email();
        $eventId = $this->faker->uuid();
        $occurredOn = $this->faker->date();

        $event = new PasswordChangedEvent($userId, $email, $eventId, $occurredOn);

        $this->assertEquals($eventId, $event->eventId());
    }
}
