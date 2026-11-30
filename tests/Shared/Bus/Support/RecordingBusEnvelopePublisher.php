<?php

declare(strict_types=1);

namespace App\Tests\Shared\Bus\Support;

use App\Shared\Application\Bus\Event\BusEnvelopePublisherInterface;
use App\Shared\Application\DTO\BusEnvelope;
use RuntimeException;
use Symfony\Contracts\Service\ResetInterface;

/**
 * Test double of the Kafka publisher: records the envelopes instead of
 * writing them, and can simulate a broker outage.
 */
final class RecordingBusEnvelopePublisher implements
    BusEnvelopePublisherInterface,
    ResetInterface
{
    /** @var list<BusEnvelope> */
    private array $published = [];

    private bool $brokerDown = false;

    #[\Override]
    public function publish(BusEnvelope $envelope): void
    {
        if ($this->brokerDown) {
            throw new RuntimeException('The Kafka broker is down.');
        }

        $this->published[] = $envelope;
    }

    public function simulateBrokerOutage(): void
    {
        $this->brokerDown = true;
    }

    public function restoreBroker(): void
    {
        $this->brokerDown = false;
    }

    /**
     * @return list<BusEnvelope>
     */
    public function published(): array
    {
        return $this->published;
    }

    #[\Override]
    public function reset(): void
    {
        $this->published = [];
        $this->brokerDown = false;
    }
}
