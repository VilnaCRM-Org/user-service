<?php

declare(strict_types=1);

namespace App\User\Application\MessageHandler;

use App\Shared\Application\Bus\Event\BusEnvelopePublisherInterface;
use App\User\Application\Message\PublishAccountNotificationMessage;
use Symfony\Component\Messenger\Attribute\AsMessageHandler;

/**
 * Writes an account notification to the company bus.
 *
 * A failure is not caught: Messenger retries the message with backoff and
 * then moves it to the failure transport, so no notification is lost and the
 * request that caused it never waited for the broker.
 */
#[AsMessageHandler]
final readonly class PublishAccountNotificationMessageHandler
{
    public function __construct(private BusEnvelopePublisherInterface $publisher)
    {
    }

    public function __invoke(PublishAccountNotificationMessage $message): void
    {
        $this->publisher->publish($message->envelope);
    }
}
