<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Factory\Event;

use App\OAuth\Domain\Factory\Event\OAuthEventFactory;
use App\Tests\Unit\UnitTestCase;

final class OAuthEventFactorySocialIdentityTest extends UnitTestCase
{
    public function testCreateSocialIdentityLinkedReturnsEvent(): void
    {
        $userId = $this->faker->uuid();
        $provider = $this->faker->word();
        $sessionId = $this->faker->uuid();
        $eventId = $this->faker->uuid();

        $event = (new OAuthEventFactory())->createSocialIdentityLinked(
            $userId,
            $provider,
            $sessionId,
            $eventId
        );

        $this->assertSame($userId, $event->userId);
        $this->assertSame($provider, $event->provider);
        $this->assertSame($sessionId, $event->sessionId);
        $this->assertSame($eventId, $event->eventId());
    }

    public function testCreateSocialIdentityUnlinkedReturnsEvent(): void
    {
        $userId = $this->faker->uuid();
        $provider = $this->faker->word();
        $sessionId = $this->faker->uuid();
        $eventId = $this->faker->uuid();

        $event = (new OAuthEventFactory())->createSocialIdentityUnlinked(
            $userId,
            $provider,
            $sessionId,
            $eventId
        );

        $this->assertSame($userId, $event->userId);
        $this->assertSame($provider, $event->provider);
        $this->assertSame($sessionId, $event->sessionId);
        $this->assertSame($eventId, $event->eventId());
    }
}
