<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Application\EventSubscriber;

use App\Tests\Integration\TestEmailSendingUtils;
use App\Tests\Integration\User\UserIntegrationTestCase;
use App\User\Application\EventSubscriber\EmailChangedEventSubscriber;
use App\User\Domain\Event\EmailChangedEvent;

final class EmailChangedEventSubscriberTest extends UserIntegrationTestCase
{
    private EmailChangedEventSubscriber $subscriber;
    private TestEmailSendingUtils $emailUtils;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->subscriber = $this->container->get(
            EmailChangedEventSubscriber::class
        );
        $this->emailUtils = new TestEmailSendingUtils($this->container);
    }

    public function testOldAddressIsNotified(): void
    {
        $oldEmail = $this->faker->email();
        $event = new EmailChangedEvent(
            $this->faker->uuid(),
            $this->faker->email(),
            $oldEmail,
            $this->faker->uuid()
        );

        $this->subscriber->__invoke($event);

        $this->emailUtils->assertEmailWasSent($this->getMailerEvent(), $oldEmail);
    }
}
