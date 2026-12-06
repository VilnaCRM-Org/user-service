<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Application\EventSubscriber;

use App\Tests\Integration\TestEmailSendingUtils;
use App\User\Application\EventSubscriber\ConfirmationEmailSentEventSubscriber;
use App\User\Domain\Entity\ConfirmationToken;
use App\User\Domain\Event\ConfirmationEmailSentEvent;
use App\User\Domain\Repository\TokenRepositoryInterface;
use Symfony\Bridge\Twig\Mime\TemplatedEmail;

final class ConfirmationEmailSendEventSubscriberTest extends UserEventSubscriberIntegrationTestCase
{
    private ConfirmationEmailSentEventSubscriber $subscriber;
    private TestEmailSendingUtils $emailUtils;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->subscriber = $this->container->get(
            ConfirmationEmailSentEventSubscriber::class
        );
        $this->emailUtils = new TestEmailSendingUtils($this->container);
    }

    public function testConfirmationEmailSent(): void
    {
        $tokenValue = $this->faker->uuid();
        $emailAddress = $this->faker->email();
        $this->saveCurrentToken($tokenValue);
        $event = new ConfirmationEmailSentEvent(
            $tokenValue,
            $emailAddress,
            $this->faker->uuid()
        );

        $this->subscriber->__invoke($event);

        $message = $this->getMailerEvent()->getMessage();
        $this->assertInstanceOf(TemplatedEmail::class, $message);
        $confirmationUrl = 'http://localhost:3000/confirm-email?token='
            . urlencode($tokenValue);
        // the mailer renders the template and then clears the e-mail context
        $this->assertStringContainsString(
            htmlspecialchars($confirmationUrl, ENT_QUOTES),
            (string) $message->getHtmlBody()
        );
        $this->emailUtils->assertEmailWasSent($this->getMailerEvent(), $emailAddress);
    }

    private function saveCurrentToken(string $tokenValue): void
    {
        $this->container->get(TokenRepositoryInterface::class)->save(
            new ConfirmationToken(
                hash('sha256', $tokenValue),
                $this->faker->uuid(),
                $tokenValue
            )
        );
    }
}
