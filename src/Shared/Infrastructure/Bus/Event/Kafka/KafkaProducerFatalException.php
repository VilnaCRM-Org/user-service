<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Event\Kafka;

use Symfony\Component\Messenger\Exception\StopWorkerException;

/**
 * The idempotent producer hit a fatal error and cannot send any more records.
 *
 * Messenger stops the worker after the message that raised it, and
 * Supervisor starts a fresh process with a fresh producer.
 */
final class KafkaProducerFatalException extends StopWorkerException
{
    public function __construct(string $reason, ?\Throwable $previous = null)
    {
        parent::__construct(sprintf(
            'The Kafka producer failed fatally and the worker must restart: %s.',
            $reason
        ), 0, $previous);
    }
}
