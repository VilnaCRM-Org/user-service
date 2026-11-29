<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\EventSubscriber;

use App\Shared\Application\Observability\Emitter\BusinessMetricsEmitterInterface;
use App\Shared\Application\Observability\Factory\EventSubscriberFailureMetricFactoryInterface;
use App\Shared\Infrastructure\Bus\Event\DefensiveEventSubscriberDecorator;
use App\Tests\Unit\UnitTestCase;
use App\Tests\Unit\User\Application\Factory\Stub\AccountNotificationFactoryFixture;
use App\User\Application\EventSubscriber\AccountNotificationEventSubscriber;
use App\User\Application\Message\PublishAccountNotificationMessage;
use App\User\Domain\Event\AllSessionsRevokedEvent;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\Event\PasswordChangedEvent;
use App\User\Domain\Event\PasswordResetConfirmedEvent;
use App\User\Domain\Event\TwoFactorDisabledEvent;
use App\User\Domain\Event\TwoFactorEnabledEvent;
use App\User\Domain\Event\UserUpdatedEvent;
use PHPUnit\Framework\MockObject\MockObject;
use Psr\Log\NullLogger;
use RuntimeException;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\MessageBusInterface;

final class AccountNotificationEventSubscriberTest extends UnitTestCase
{
    private const USER_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e55';

    private MessageBusInterface&MockObject $messageBus;
    private AccountNotificationEventSubscriber $subscriber;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->messageBus = $this->createMock(MessageBusInterface::class);
        $this->subscriber = new AccountNotificationEventSubscriber(
            AccountNotificationFactoryFixture::create(),
            $this->messageBus,
            true
        );
    }

    public function testQueuesExactlyOneNotificationForAnAccountChange(): void
    {
        $event = new PasswordChangedEvent(
            self::USER_ID,
            $this->faker->email(),
            $this->faker->uuid()
        );
        $dispatched = [];
        $this->messageBus->expects($this->once())
            ->method('dispatch')
            ->willReturnCallback(
                static function (object $message) use (&$dispatched): Envelope {
                    $dispatched[] = $message;

                    return new Envelope($message);
                }
            );

        ($this->subscriber)($event);

        self::assertCount(1, $dispatched);
        self::assertInstanceOf(PublishAccountNotificationMessage::class, $dispatched[0]);
        self::assertSame('user.account.password_changed', $dispatched[0]->envelope->type());
        self::assertSame(self::USER_ID, $dispatched[0]->envelope->userId());
    }

    public function testQueuesNothingWhileTheKillSwitchIsOff(): void
    {
        $this->messageBus->expects($this->never())->method('dispatch');
        $subscriber = new AccountNotificationEventSubscriber(
            AccountNotificationFactoryFixture::create(),
            $this->messageBus,
            false
        );

        $subscriber(new PasswordChangedEvent(
            self::USER_ID,
            $this->faker->email(),
            $this->faker->uuid()
        ));
        $subscriber(new PasswordResetConfirmedEvent(self::USER_ID, $this->faker->uuid()));
    }

    public function testQueuesAPasswordResetNotificationWhileTheKillSwitchIsOn(): void
    {
        $this->messageBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback(
                static fn (PublishAccountNotificationMessage $message): bool => $message
                    ->envelope->type() === 'user.account.password_reset'
            ))
            ->willReturnCallback(
                static fn (object $message): Envelope => new Envelope($message)
            );

        ($this->subscriber)(
            new PasswordResetConfirmedEvent(self::USER_ID, $this->faker->uuid())
        );
    }

    public function testQueuesNothingForAnUpdateThatKeepsTheName(): void
    {
        $this->messageBus->expects($this->never())->method('dispatch');

        ($this->subscriber)(new UserUpdatedEvent(
            self::USER_ID,
            $this->faker->email(),
            null,
            false,
            $this->faker->uuid()
        ));
    }

    public function testSubscribesToEveryAccountChangeOfTheTable(): void
    {
        self::assertSame(
            [
                PasswordChangedEvent::class,
                PasswordResetConfirmedEvent::class,
                EmailChangedEvent::class,
                UserUpdatedEvent::class,
                TwoFactorEnabledEvent::class,
                TwoFactorDisabledEvent::class,
                AllSessionsRevokedEvent::class,
            ],
            $this->subscriber->subscribedTo()
        );
    }

    public function testAnUnavailableQueueNeverFailsTheOperationThatCausedTheEvent(): void
    {
        $this->messageBus->method('dispatch')
            ->willThrowException(new RuntimeException('Redis is down'));
        $decorated = new DefensiveEventSubscriberDecorator(
            $this->subscriber,
            new NullLogger(),
            $this->createMock(BusinessMetricsEmitterInterface::class),
            $this->createMock(EventSubscriberFailureMetricFactoryInterface::class)
        );

        $decorated(new TwoFactorEnabledEvent(
            self::USER_ID,
            $this->faker->email(),
            $this->faker->uuid()
        ));

        $this->addToAssertionCount(1);
    }
}
