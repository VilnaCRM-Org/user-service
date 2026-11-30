<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserContext;

use App\Tests\Shared\Bus\Support\BusEnvelopeEncoderFixture;
use App\User\Application\Message\PublishAccountNotificationMessage;
use Behat\Behat\Context\Context;
use PHPUnit\Framework\Assert;
use Symfony\Component\DependencyInjection\Attribute\Autowire;
use Symfony\Component\Messenger\Transport\TransportInterface;

/**
 * Reads the account notifications that the API queued for notification-service.
 *
 * Behat drives the API over real HTTP, so the web server writes the messages
 * to the Redis stream of the `notification-events` transport and this process
 * drains the same stream.
 */
final class AccountNotificationContext implements Context
{
    /** @var list<PublishAccountNotificationMessage> */
    private array $queued = [];

    public function __construct(
        #[Autowire(service: 'messenger.transport.notification-events')]
        private readonly TransportInterface $transport
    ) {
    }

    /**
     * @BeforeScenario
     */
    public function forgetEarlierNotifications(): void
    {
        $this->drain();
        $this->queued = [];
    }

    /**
     * @Then the queued account notifications should be :types
     */
    public function theQueuedAccountNotificationsShouldBe(string $types): void
    {
        $actual = $this->queuedTypes();
        sort($actual);
        $expected = array_map('trim', explode(',', $types));
        sort($expected);

        Assert::assertSame($expected, $actual);
    }

    /**
     * @Then exactly one :type account notification should be queued
     */
    public function exactlyOneAccountNotificationShouldBeQueued(string $type): void
    {
        Assert::assertCount(
            1,
            array_keys($this->queuedTypes(), $type, true),
            sprintf('Queued: %s', implode(', ', $this->queuedTypes()))
        );
    }

    /**
     * @Then no account notification should be queued
     */
    public function noAccountNotificationShouldBeQueued(): void
    {
        Assert::assertSame([], $this->queuedTypes());
    }

    /**
     * @Then every queued account notification should be addressed to user :userId
     */
    public function everyQueuedAccountNotificationShouldBeAddressedToUser(string $userId): void
    {
        $messages = $this->queuedMessages();
        Assert::assertNotSame([], $messages);

        foreach ($messages as $message) {
            Assert::assertSame($userId, $message->envelope->userId());
        }
    }

    /**
     * @Then no queued account notification should contain :text
     */
    public function noQueuedAccountNotificationShouldContain(string $text): void
    {
        foreach ($this->queuedMessages() as $message) {
            $json = BusEnvelopeEncoderFixture::encode($message->envelope);
            Assert::assertStringNotContainsString($text, $json);
        }
    }

    /**
     * @return list<string>
     */
    private function queuedTypes(): array
    {
        return array_map(
            static fn (PublishAccountNotificationMessage $item): string => $item->envelope->type(),
            $this->queuedMessages()
        );
    }

    /**
     * @return list<PublishAccountNotificationMessage>
     */
    private function queuedMessages(): array
    {
        $this->queued = [...$this->queued, ...$this->drain()];

        return $this->queued;
    }

    /**
     * @return list<PublishAccountNotificationMessage>
     */
    private function drain(): array
    {
        $messages = [];

        do {
            $envelopes = iterator_to_array($this->transport->get(), false);

            foreach ($envelopes as $envelope) {
                $message = $envelope->getMessage();
                Assert::assertInstanceOf(PublishAccountNotificationMessage::class, $message);
                $messages[] = $message;
                $this->transport->ack($envelope);
            }
        } while ($envelopes !== []);

        return $messages;
    }
}
