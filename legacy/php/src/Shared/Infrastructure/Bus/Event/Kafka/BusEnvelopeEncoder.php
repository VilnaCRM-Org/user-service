<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Bus\Event\Kafka;

use App\Shared\Application\Bus\Event\BusEnvelopeTooLargeException;
use App\Shared\Application\DTO\BusEnvelope;
use Symfony\Component\Serializer\Encoder\JsonEncoder;
use Symfony\Component\Serializer\SerializerInterface;

/**
 * Encodes a bus envelope into the JSON record value notification-service
 * reads, and refuses a value above its 64 KiB limit, which the consumer would
 * skip silently. Slashes and unicode stay unescaped.
 */
final readonly class BusEnvelopeEncoder
{
    private const RECORD_MAX_BYTES = 65536;

    public function __construct(private SerializerInterface $serializer)
    {
    }

    public function encode(BusEnvelope $envelope): string
    {
        $json = $this->serializer->encode(
            $envelope->toArray(),
            JsonEncoder::FORMAT,
            [
                'json_encode_options' => JSON_THROW_ON_ERROR
                    | JSON_UNESCAPED_SLASHES
                    | JSON_UNESCAPED_UNICODE,
            ]
        );

        $size = strlen($json);
        if ($size > self::RECORD_MAX_BYTES) {
            throw new BusEnvelopeTooLargeException($size, self::RECORD_MAX_BYTES);
        }

        return $json;
    }
}
