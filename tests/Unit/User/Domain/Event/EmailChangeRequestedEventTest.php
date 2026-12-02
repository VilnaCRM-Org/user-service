<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Event;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Event\EmailChangeRequestedEvent;

final class EmailChangeRequestedEventTest extends UnitTestCase
{
    public function testCreateEvent(): void
    {
        $event = new EmailChangeRequestedEvent(
            'user-id',
            'old@example.com',
            'new@example.com',
            'event-id'
        );

        $this->assertSame('user-id', $event->userId);
        $this->assertSame('old@example.com', $event->oldEmail);
        $this->assertSame('new@example.com', $event->newEmail);
        $this->assertSame('event-id', $event->eventId());
    }

    public function testPrimitivesRoundTrip(): void
    {
        $occurredOn = $this->faker->date();
        $event = new EmailChangeRequestedEvent(
            $this->faker->uuid(),
            $this->faker->email(),
            $this->faker->email(),
            $this->faker->uuid(),
            $occurredOn
        );

        $copy = EmailChangeRequestedEvent::fromPrimitives(
            $event->toPrimitives(),
            $event->eventId(),
            $occurredOn
        );

        $this->assertEquals($event, $copy);
        $this->assertSame($occurredOn, $copy->occurredOn());
    }

    public function testEventName(): void
    {
        $this->assertSame('email.change_requested', EmailChangeRequestedEvent::eventName());
    }
}
