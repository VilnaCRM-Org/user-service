<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Application\EventSubscriber;

use App\Tests\Integration\TestEmailSendingUtils;
use App\Tests\Integration\User\UserIntegrationTestCase;
use App\User\Application\EventSubscriber\PasswordChangedEventSubscriber;
use App\User\Domain\Event\PasswordChangedEvent;

final class PasswordChangedEventSubscriberTest extends UserIntegrationTestCase
{
    private PasswordChangedEventSubscriber $subscriber;
    private TestEmailSendingUtils $emailUtils;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->subscriber = $this->container->get(
            PasswordChangedEventSubscriber::class
        );
        $this->emailUtils = new TestEmailSendingUtils($this->container);
    }

    public function testConfirmationEmailSent(): void
    {
        $emailAddress = $this->faker->email();
        $event = new PasswordChangedEvent(
            $this->faker->uuid(),
            $emailAddress,
            $this->faker->uuid()
        );

        $this->subscriber->__invoke($event);
        $this->emailUtils->assertEmailWasSent($this->getMailerEvent(), $emailAddress);
    }
}
