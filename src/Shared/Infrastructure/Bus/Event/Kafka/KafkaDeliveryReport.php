<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Event\Kafka;

/**
 * Collects the broker's verdict on the record being produced.
 *
 * librdkafka reports delivery asynchronously, from the delivery report
 * callback; the publisher resets the report before a record and reads it
 * after the flush.
 */
final class KafkaDeliveryReport
{
    private ?string $failure = null;

    public function reset(): void
    {
        $this->failure = null;
    }

    public function record(int $errorCode, ?string $errorMessage): void
    {
        if ($errorCode === RD_KAFKA_RESP_ERR_NO_ERROR) {
            return;
        }

        $this->failure = $errorMessage ?? 'unknown error';
    }

    public function failure(): ?string
    {
        return $this->failure;
    }
}
