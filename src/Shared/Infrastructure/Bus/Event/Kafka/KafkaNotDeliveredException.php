<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Event\Kafka;

final class KafkaNotDeliveredException extends KafkaPublishException
{
    public function __construct(string $envelopeId, string $reason)
    {
        parent::__construct(sprintf(
            'Kafka refused envelope %s: %s.',
            $envelopeId,
            $reason
        ));
    }
}
