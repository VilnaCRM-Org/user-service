<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Event\Kafka;

final class KafkaNotFlushedException extends KafkaPublishException
{
    public function __construct(string $envelopeId, int $errorCode)
    {
        parent::__construct(sprintf(
            'Kafka did not acknowledge envelope %s in time (rdkafka error %d).',
            $envelopeId,
            $errorCode
        ));
    }
}
