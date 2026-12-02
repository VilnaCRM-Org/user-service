<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Factory\Event;

use App\OAuth\Domain\Factory\Event\OAuthEventFactory;
use App\Tests\Unit\UnitTestCase;
use PHPUnit\Framework\Attributes\DataProvider;

final class OAuthEventFactorySocialIdentityTest extends UnitTestCase
{
    #[DataProvider('factoryMethodProvider')]
    public function testCreateSocialIdentityEventReturnsEvent(string $method): void
    {
        $userId = $this->faker->uuid();
        $provider = $this->faker->word();
        $sessionId = $this->faker->uuid();
        $eventId = $this->faker->uuid();

        $event = (new OAuthEventFactory())->{$method}(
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

    /**
     * @return array<string, array{string}>
     */
    public static function factoryMethodProvider(): array
    {
        return [
            'linked' => ['createSocialIdentityLinked'],
            'unlinked' => ['createSocialIdentityUnlinked'],
        ];
    }
}
