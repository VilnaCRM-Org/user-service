<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Event\Kafka;

/**
 * Collects the broker's verdict on the record being produced.
 *
 * librdkafka reports delivery asynchronously, from the delivery report
 * callback; the publisher resets the report before a record and reads it
 * after the flush. A fatal producer error is kept for the life of the process.
 */
final class KafkaDeliveryReport
{
    private ?string $failure = null;
    private ?string $fatalError = null;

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
        $this->recordError($errorCode, $this->failure);
    }

    /**
     * Remembers a fatal error of the idempotent producer. Unlike a delivery
     * failure it is never reset: the producer cannot recover, so the process
     * that owns it must restart.
     */
    public function recordError(int $errorCode, string $reason): void
    {
        if ($errorCode === RD_KAFKA_RESP_ERR__FATAL) {
            $this->fatalError = $reason;
        }
    }

    public function fatalError(): ?string
    {
        return $this->fatalError;
    }

    public function failure(): ?string
    {
        return $this->failure;
    }
}
