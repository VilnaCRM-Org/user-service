<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Factory\Event;

use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Factory\Event\EmailChangeRequestedEventFactory;
use App\User\Domain\Factory\UserFactory;

final class EmailChangeRequestedEventFactoryTest extends UnitTestCase
{
    public function testCreateCarriesTheCurrentAndTheRequestedAddress(): void
    {
        $userId = $this->faker->uuid();
        $email = $this->faker->email();
        $newEmail = $this->faker->email();
        $user = (new UserFactory())->create(
            $email,
            $this->faker->name(),
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($userId)
        );
        $eventId = $this->faker->uuid();

        $event = (new EmailChangeRequestedEventFactory())->create($user, $newEmail, $eventId);

        $this->assertSame($userId, $event->userId);
        $this->assertSame($email, $event->oldEmail);
        $this->assertSame($newEmail, $event->newEmail);
        $this->assertSame($eventId, $event->eventId());
    }
}
