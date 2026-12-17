<?php

declare(strict_types=1);

namespace App\Tests\Shared\Bus\Support;

use App\Shared\Application\DTO\BusEnvelope;
use App\Shared\Infrastructure\Bus\Event\Kafka\BusEnvelopeEncoder;
use Symfony\Component\Serializer\Encoder\JsonEncoder;
use Symfony\Component\Serializer\Serializer;

/**
 * Builds the envelope encoder the way the container does, for tests.
 */
final class BusEnvelopeEncoderFixture
{
    public static function create(): BusEnvelopeEncoder
    {
        return new BusEnvelopeEncoder(new Serializer([], [new JsonEncoder()]));
    }

    public static function encode(BusEnvelope $envelope): string
    {
        return self::create()->encode($envelope);
    }
}
