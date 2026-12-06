<?php

declare(strict_types=1);

namespace App\Shared\Application\Bus\Event;

use App\Shared\Application\DTO\BusEnvelope;

interface BusEnvelopePublisherInterface
{
    /**
     * Writes the envelope to the company event bus and returns once the
     * broker acknowledged it.
     *
     * @throws \Throwable when the broker did not acknowledge the record, so
     *                    that the caller can retry it
     */
    public function publish(BusEnvelope $envelope): void;
}
