<?php

declare(strict_types=1);

namespace App\Shared\Application\Bus\Guard;

use App\Shared\Application\Factory\DelayedEnvelopeFactory;
use Symfony\Component\DependencyInjection\Attribute\Autowire;
use Symfony\Component\Messenger\MessageBusInterface;
use Symfony\Component\Messenger\Stamp\RedeliveryStamp;
use Symfony\Component\Messenger\Stamp\StampInterface;
use WeakMap;

/**
 * Sends a message that another worker holds again, after the lease, without spending a retry.
 *
 * The RedeliveryStamp of a received message can be remembered, so a handler that does not see
 * its envelope keeps the retry count of the message when it reschedules it. A remembered stamp
 * is added unless the caller passes its own, and it is forgotten once the message is sent. The
 * bus is lazy because IdempotentMessageMiddleware, which uses this class, is a part of it.
 */
final class BusyMessageRescheduler
{
    /**
     * @var WeakMap<object, RedeliveryStamp>
     */
    private WeakMap $redeliveries;

    public function __construct(
        #[Autowire(service: 'messenger.bus.default', lazy: true)]
        private readonly MessageBusInterface $bus,
        private readonly DelayedEnvelopeFactory $delayedEnvelopeFactory
    ) {
        $this->redeliveries = new WeakMap();
    }

    public function remember(object $message, RedeliveryStamp $redelivery): void
    {
        $this->redeliveries[$message] = $redelivery;
    }

    public function reschedule(object $message, StampInterface ...$stamps): void
    {
        $remembered = $this->redeliveries[$message] ?? null;
        unset($this->redeliveries[$message]);

        $this->bus->dispatch(
            $this->delayedEnvelopeFactory->create(
                $message,
                ...$this->withRedelivery($stamps, $remembered)
            )
        );
    }

    /**
     * @param list<StampInterface> $stamps
     *
     * @return list<StampInterface>
     */
    private function withRedelivery(array $stamps, ?RedeliveryStamp $remembered): array
    {
        $hasRedelivery = array_filter(
            $stamps,
            static fn (StampInterface $stamp): bool => $stamp instanceof RedeliveryStamp
        ) !== [];

        return $remembered === null || $hasRedelivery
            ? $stamps
            : [...$stamps, $remembered];
    }
}
