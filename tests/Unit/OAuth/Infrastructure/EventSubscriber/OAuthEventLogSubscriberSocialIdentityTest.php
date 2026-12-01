<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\EventSubscriber;

use App\OAuth\Domain\Event\SocialIdentityDomainEvent;
use App\OAuth\Domain\Event\SocialIdentityLinkedEvent;
use App\OAuth\Domain\Event\SocialIdentityUnlinkedEvent;
use App\OAuth\Infrastructure\EventSubscriber\OAuthEventLogSubscriber;
use App\Tests\Unit\UnitTestCase;
use PHPUnit\Framework\MockObject\MockObject;
use Psr\Log\LoggerInterface;

final class OAuthEventLogSubscriberSocialIdentityTest extends UnitTestCase
{
    private LoggerInterface&MockObject $logger;
    private OAuthEventLogSubscriber $subscriber;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->logger = $this->createMock(LoggerInterface::class);
        $this->subscriber = new OAuthEventLogSubscriber($this->logger);
    }

    public function testInvokeLogsLinkedWithItsSessionButNoProviderAccountData(): void
    {
        $event = new SocialIdentityLinkedEvent(
            $this->faker->uuid(),
            'github',
            $this->faker->uuid(),
            $this->faker->uuid(),
        );

        $context = $this->logAndAssertCommonFields(
            $event,
            'Social identity linked',
            'oauth.social_identity_linked'
        );

        $this->assertSame($event->sessionId, $context['sessionId']);
        $this->assertCount(5, $context);
    }

    public function testInvokeLogsUnlinkedWithSession(): void
    {
        $event = new SocialIdentityUnlinkedEvent(
            $this->faker->uuid(),
            'google',
            $this->faker->uuid(),
            $this->faker->uuid(),
        );

        $context = $this->logAndAssertCommonFields(
            $event,
            'Social identity unlinked',
            'oauth.social_identity_unlinked'
        );

        $this->assertSame($event->sessionId, $context['sessionId']);
    }

    /**
     * @return array<string, string>
     */
    private function logAndAssertCommonFields(
        SocialIdentityDomainEvent $event,
        string $message,
        string $eventName
    ): array {
        $context = [];
        $this->expectInfoLog($message, $context);

        $this->subscriber->__invoke($event);

        $this->assertSame($eventName, $context['event']);
        $this->assertSame($event->userId, $context['userId']);
        $this->assertSame($event->provider, $context['provider']);
        $this->assertSame($event->occurredOn(), $context['timestamp']);

        return $context;
    }

    /**
     * @param array<string, string> $capturedContext
     */
    private function expectInfoLog(string $message, array &$capturedContext): void
    {
        $this->logger->expects($this->once())
            ->method('info')
            ->with(
                $message,
                $this->callback(static function (array $context) use (&$capturedContext): bool {
                    $capturedContext = $context;

                    return true;
                }),
            );
    }
}
