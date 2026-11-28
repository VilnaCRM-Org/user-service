<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\Publisher;

use App\OAuth\Domain\Event\SocialIdentityLinkedEvent;
use App\OAuth\Domain\Event\SocialIdentityUnlinkedEvent;
use App\OAuth\Domain\Factory\Event\OAuthEventFactoryInterface;
use App\OAuth\Infrastructure\Publisher\OAuthPublisher;
use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\EventIdFactoryInterface;
use PHPUnit\Framework\MockObject\MockObject;

final class OAuthPublisherSocialIdentityTest extends UnitTestCase
{
    private EventBusInterface&MockObject $eventBus;
    private EventIdFactoryInterface&MockObject $eventIdFactory;
    private OAuthEventFactoryInterface&MockObject $eventFactory;
    private OAuthPublisher $publisher;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->eventBus = $this->createMock(EventBusInterface::class);
        $this->eventIdFactory = $this->createMock(EventIdFactoryInterface::class);
        $this->eventFactory = $this->createMock(OAuthEventFactoryInterface::class);

        $this->publisher = new OAuthPublisher(
            $this->eventBus,
            $this->eventIdFactory,
            $this->eventFactory,
        );
    }

    public function testPublishSocialIdentityLinkedPublishesEvent(): void
    {
        $userId = $this->faker->uuid();
        $provider = $this->faker->word();
        $eventId = $this->faker->uuid();
        $event = new SocialIdentityLinkedEvent($userId, $provider, $eventId);

        $this->eventIdFactory->expects($this->once())
            ->method('generate')
            ->willReturn($eventId);
        $this->eventFactory->expects($this->once())
            ->method('createSocialIdentityLinked')
            ->with($userId, $provider, $eventId)
            ->willReturn($event);
        $this->eventBus->expects($this->once())
            ->method('publish')
            ->with($event);

        $this->publisher->publishSocialIdentityLinked($userId, $provider);
    }

    public function testPublishSocialIdentityUnlinkedPublishesEvent(): void
    {
        $userId = $this->faker->uuid();
        $provider = $this->faker->word();
        $sessionId = $this->faker->uuid();
        $eventId = $this->faker->uuid();
        $event = new SocialIdentityUnlinkedEvent($userId, $provider, $sessionId, $eventId);

        $this->eventIdFactory->expects($this->once())
            ->method('generate')
            ->willReturn($eventId);
        $this->eventFactory->expects($this->once())
            ->method('createSocialIdentityUnlinked')
            ->with($userId, $provider, $sessionId, $eventId)
            ->willReturn($event);
        $this->eventBus->expects($this->once())
            ->method('publish')
            ->with($event);

        $this->publisher->publishSocialIdentityUnlinked($userId, $provider, $sessionId);
    }
}
