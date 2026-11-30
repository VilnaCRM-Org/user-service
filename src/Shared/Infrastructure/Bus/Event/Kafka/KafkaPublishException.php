<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Event\Kafka;

use RuntimeException;

/**
 * The broker did not durably accept a record, so the caller must retry it.
 */
abstract class KafkaPublishException extends RuntimeException
{
}
