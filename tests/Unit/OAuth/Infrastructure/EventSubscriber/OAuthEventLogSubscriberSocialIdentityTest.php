<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\EventSubscriber;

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

    public function testInvokeLogsLinkedWithoutAnyProviderAccountData(): void
    {
        $event = new SocialIdentityLinkedEvent(
            $this->faker->uuid(),
            'github',
            $this->faker->uuid(),
        );
        $context = [];

        $this->expectInfoLog('Social identity linked', $context);

        $this->subscriber->__invoke($event);

        $this->assertSame('oauth.social_identity_linked', $context['event']);
        $this->assertSame($event->userId, $context['userId']);
        $this->assertSame('github', $context['provider']);
        $this->assertSame($event->occurredOn(), $context['timestamp']);
        $this->assertCount(4, $context);
    }

    public function testInvokeLogsUnlinkedWithSession(): void
    {
        $event = new SocialIdentityUnlinkedEvent(
            $this->faker->uuid(),
            'google',
            $this->faker->uuid(),
            $this->faker->uuid(),
        );
        $context = [];

        $this->expectInfoLog('Social identity unlinked', $context);

        $this->subscriber->__invoke($event);

        $this->assertSame('oauth.social_identity_unlinked', $context['event']);
        $this->assertSame($event->userId, $context['userId']);
        $this->assertSame('google', $context['provider']);
        $this->assertSame($event->sessionId, $context['sessionId']);
        $this->assertSame($event->occurredOn(), $context['timestamp']);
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
