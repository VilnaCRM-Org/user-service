<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\MessageHandler;

use App\Shared\Application\Bus\Event\BusEnvelopePublisherInterface;
use App\Shared\Application\DTO\BusEnvelope;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Message\PublishAccountNotificationMessage;
use App\User\Application\MessageHandler\PublishAccountNotificationMessageHandler;
use PHPUnit\Framework\MockObject\MockObject;
use RuntimeException;

final class PublishAccountNotificationMessageHandlerTest extends UnitTestCase
{
    private BusEnvelopePublisherInterface&MockObject $publisher;
    private PublishAccountNotificationMessageHandler $handler;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->publisher = $this->createMock(BusEnvelopePublisherInterface::class);
        $this->handler = new PublishAccountNotificationMessageHandler($this->publisher);
    }

    public function testPublishesTheQueuedEnvelope(): void
    {
        $envelope = $this->envelope();
        $this->publisher->expects($this->once())
            ->method('publish')
            ->with($this->identicalTo($envelope));

        ($this->handler)(new PublishAccountNotificationMessage($envelope));
    }

    public function testALostBrokerFailsTheMessageSoThatMessengerRetriesIt(): void
    {
        $this->publisher->method('publish')
            ->willThrowException(new RuntimeException('Kafka is down'));

        $this->expectException(RuntimeException::class);

        ($this->handler)(new PublishAccountNotificationMessage($this->envelope()));
    }

    public function testTheMessageIsKeyedOnTheEnvelopeId(): void
    {
        $envelope = $this->envelope();

        self::assertSame(
            $envelope->id(),
            (new PublishAccountNotificationMessage($envelope))->idempotencyKey()
        );
    }

    private function envelope(): BusEnvelope
    {
        return new BusEnvelope(
            '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e44',
            'user.account.password_changed',
            '2026-11-28T10:15:30Z',
            ['code' => 'password_changed'],
            '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e55'
        );
    }
}
